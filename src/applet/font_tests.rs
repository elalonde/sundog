//! The two font families that the layout tests measure with, the one
//! helper that runs a test with the theme's font set to one of them, and
//! the tests of the lines that the view measures in the font it draws with.
//!
//! sundog draws with the font that the user sets in COSMIC and names no
//! family of its own, so a size that holds its text in one font may cut or
//! crowd it in another. The tests therefore run in two installed families:
//! the test font, which a bare Debian system falls back to, and a second
//! family of other widths and a taller line. This file is the only place
//! of the tests that names them; the check of the build setup reads the
//! table below to find the names that no other file may hold.

use std::sync::Arc;

use cosmic::iced::advanced::graphics::text::{Text, cosmic_text, font_system};
use cosmic::iced::core::layout::{Layout, Limits, Node};
use cosmic::iced::core::widget::Tree;
use cosmic::iced::core::{Rectangle, Size, mouse, renderer};

// The tests of other files take the measuring renderer from here, with
// the font families.
pub(super) use super::forecast::measuring_renderer;
use super::forecast::{SOURCE_SIZE, menu_line, source_text};
use super::measure::{LARGE_LINE, LARGE_LINE_ROOM, line_for, text_at, text_in};
use super::settings_ui::top_row_height;
use super::test_page::TestPage;
use super::tests::CONTENT_WIDTH;
use super::*;
use crate::popup::HourView;

/// A font family of the tests and the Debian package that installs it.
pub(super) struct Family {
    pub(super) name: &'static str,
    pub(super) package: &'static str,
}

/// The test font first, then the second family.
pub(super) const FAMILIES: [Family; 2] = [
    Family {
        name: "DejaVu Sans",
        package: "fonts-dejavu-core",
    },
    Family {
        name: "Andika",
        package: "fonts-sil-andika",
    },
];

/// The variable that tells a test binary started by [`in_family`] which
/// family its one test runs in.
const FAMILY_VAR: &str = "SUNDOG_TEST_FAMILY";

/// The path of this module's tests in the test binary.
const MODULE: &str = "applet::font_tests::";

/// Words like those of the popup, which both families draw whole.
const SAMPLE: &str = "Partly cloudy, 72° and a 10% chance";

/// A letter that the second family has and the test font lacks, so that a
/// text in the test font draws it with a face of the second family.
const FALLBACK_LETTER: char = '\u{526}';

/// Runs `check` with the theme's font set to `family`, from the test
/// `test` of this module, or from the test at the path `test` in the
/// crate, such as `applet::hours_tests::name`, when it holds a `::`.
///
/// The theme is global to the process, and the other tests, which run on
/// other threads at the same time, must keep drawing in the default font.
/// So the test is started again on its own in a new process of the test
/// binary, which sets the theme's font, checks that the text of the
/// popup is drawn in that family and runs `check`; in that process a call
/// for the other family does nothing. With the family missing the font
/// system draws with a fallback face, and the check of the faces fails
/// with the name of the package to install, so that a host without it
/// cannot pass a test by measuring in another font.
pub(super) fn in_family(family: &Family, test: &str, check: impl FnOnce()) {
    match std::env::var(FAMILY_VAR) {
        Ok(chosen) if chosen == family.name => {
            set_theme_font(family);
            check();
        }
        Ok(_) => {}
        Err(_) => {
            if let Err(output) = run_alone(family, test) {
                panic!("{test} fails in {}:\n{output}", family.name);
            }
        }
    }
}

/// Runs `check` in each family, as [`in_family`] does, for the test named
/// `test` in the module `module`. The caller passes `module_path!()`, so
/// that the path of the test that the new process starts follows the
/// module when it is renamed or moved; the path the test binary knows
/// leaves out the name of the crate.
pub(super) fn in_each_family(module: &str, test: &str, check: impl Fn()) {
    let (_crate, inner) = module
        .split_once("::")
        .expect("a test stands in a module of the crate");
    let path = format!("{inner}::{test}");
    for family in &FAMILIES {
        in_family(family, &path, &check);
    }
}

/// Tells a check run by [`in_each_family`] whether it runs in the test
/// font, the first family, for a check that expects other lengths in the
/// second family, whose lines are taller. Only the process of one family
/// runs the check, and the family's name is in its environment.
pub(super) fn in_test_font() -> bool {
    let chosen = std::env::var(FAMILY_VAR).expect("only a check of in_family asks for its font");
    chosen == FAMILIES[0].name
}

/// The mark before a length that [`measured_in`] prints for the process
/// that started it. The test harness prints the test's name on the same
/// line, so the mark is looked for anywhere in a line.
const MEASURE_MARK: &str = "sundog measure: ";

/// Gives the length that `measure` finds with the theme's font set to
/// `family`, for a test at the path `test` in the crate that compares a
/// length between the families.
///
/// As in [`in_family`], `measure` runs in a new process of the test
/// binary, which prints the length for this one to read. That process
/// gets `None`, so that the comparison is made once, in the process that
/// holds the lengths of both families.
pub(super) fn measured_in(
    family: &Family,
    test: &str,
    measure: impl FnOnce() -> f32,
) -> Option<f32> {
    match std::env::var(FAMILY_VAR) {
        Ok(chosen) if chosen == family.name => {
            set_theme_font(family);
            println!("{MEASURE_MARK}{}", measure());
            None
        }
        Ok(_) => None,
        Err(_) => match run_alone(family, test) {
            Ok(output) => {
                let line = output
                    .lines()
                    .find_map(|line| line.split_once(MEASURE_MARK).map(|(_, length)| length))
                    .unwrap_or_else(|| panic!("{test} printed no length:\n{output}"));
                Some(line.trim().parse().expect("the length is a number"))
            }
            Err(output) => panic!("{test} fails in {}:\n{output}", family.name),
        },
    }
}

/// Runs the test `test` of [`in_family`] alone in a new process of the
/// test binary, in `family`, and gives its output, as an error when it
/// does not pass. The test runs even when it is one that only a make
/// target asks for, since that target has already chosen to run it.
fn run_alone(family: &Family, test: &str) -> Result<String, String> {
    let path = if test.contains("::") {
        test.to_owned()
    } else {
        format!("{MODULE}{test}")
    };
    let binary = std::env::current_exe().expect("the test binary has a path");
    let output = std::process::Command::new(binary)
        .args([
            &path,
            "--exact",
            "--include-ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .env(FAMILY_VAR, family.name)
        .output()
        .expect("cannot start the test binary");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() && text.contains("1 passed") {
        Ok(text)
    } else {
        Err(text)
    }
}

/// An application with nothing in it, for libcosmic's runtime to hold
/// while it takes a new theme. The applet itself would make a config
/// folder whose name the processes of [`in_family`] would share.
struct Bare(Core);

impl cosmic::Application for Bare {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = ();
    type Message = ();
    const APP_ID: &'static str = "io.github.elalonde.sundog.Tests";

    fn core(&self) -> &Core {
        &self.0
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.0
    }

    fn init(core: Core, _: ()) -> (Self, cosmic::app::Task<()>) {
        (Self(core), cosmic::app::Task::none())
    }

    fn view(&self) -> Element<'_, ()> {
        widget::text::body("").into()
    }
}

/// Sets the theme's font to `family` where the user's setting arrives
/// when sundog runs, in libcosmic's runtime, and checks the faces that
/// draw a text at 14 px regular and at 15 px bold.
fn set_theme_font(family: &Family) {
    let mut theme = cosmic::Theme::dark().cosmic().clone();
    theme.font = cosmic::cosmic_theme::FontConfig::new(family.name);
    let mut runtime = cosmic::app::cosmic::Cosmic::new(Bare(Core::default()));
    let change = cosmic::app::Action::AppThemeChange(cosmic::Theme::custom(Arc::new(theme)));
    let _ = runtime.update(cosmic::Action::Cosmic(change));
    let texts = widget::column::with_capacity(2)
        .push(widget::text::body(SAMPLE).size(14))
        .push(
            widget::text::body(SAMPLE)
                .size(15)
                .font(cosmic::font::bold()),
        );
    let families = families_of(&drawn(texts.into()).1);
    assert!(
        families == [family.name],
        "the faces drawn are of {families:?}, not of {}: install the package {}",
        family.name,
        family.package
    );
}

/// A face of the font system: its ID and the weight it is drawn at.
pub(super) type Face = (cosmic_text::fontdb::ID, cosmic_text::fontdb::Weight);

/// Lays out `element` with no limit to its size, draws it, and gives the
/// layout and each face that draws a glyph of it, once each.
pub(super) fn drawn(element: Element<'_, Message>) -> (Node, Vec<Face>) {
    let mut element = element;
    let mut tree = Tree::new(element.as_widget());
    let mut renderer = measuring_renderer();
    let limits = Limits::new(Size::ZERO, Size::INFINITE);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let theme = cosmic::Theme::dark();
    let style = renderer::Style {
        icon_color: on_background(&theme),
        text_color: on_background(&theme),
        scale_factor: 1.0,
    };
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &theme,
        &style,
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(node.size()),
    );
    let mut faces = Vec::new();
    for layer in renderer.layers() {
        for item in layer.text.iter().flat_map(|item| item.as_slice()) {
            let Text::Paragraph { paragraph, .. } = item else {
                continue;
            };
            let Some(paragraph) = paragraph.upgrade() else {
                continue;
            };
            for run in paragraph.buffer().layout_runs() {
                for glyph in run.glyphs {
                    let face = (glyph.font_id, glyph.font_weight);
                    if !faces.contains(&face) {
                        faces.push(face);
                    }
                }
            }
        }
    }
    (node, faces)
}

/// The families of `faces`, as the font system names them, once each.
pub(super) fn families_of(faces: &[Face]) -> Vec<String> {
    let system = font_system().read().expect("the font system is usable");
    let mut families: Vec<String> = Vec::new();
    for (id, _) in faces {
        let face = system
            .db()
            .face(*id)
            .expect("a face that drew a glyph is known");
        let name = face.families[0].0.clone();
        if !families.contains(&name) {
            families.push(name);
        }
    }
    families
}

/// The tallest own line of `faces` at `size`: the ascent, the descent and
/// the line gap of each face, scaled to the size.
pub(super) fn own_line(faces: &[Face], size: u16) -> f32 {
    let mut system = font_system().write().expect("the font system is usable");
    faces
        .iter()
        .map(|(id, weight)| {
            let face = system
                .raw()
                .get_font(*id, *weight)
                .expect("a drawn face loads");
            let metrics = face.metrics();
            (metrics.ascent - metrics.descent + metrics.leading) / f32::from(metrics.units_per_em)
                * f32::from(size)
        })
        .fold(0.0, f32::max)
}

/// Checks that two lengths agree within half a pixel.
#[track_caller]
pub(super) fn assert_close(found: f32, expected: f32) {
    assert!(
        (found - expected).abs() <= 0.5,
        "{found} px is not {expected} px"
    );
}

// Each family of the tests is set as the theme's font, and the texts of
// the popup at 14 px regular and 15 px bold are drawn by faces of that
// family only.
#[test]
fn each_family_set_in_the_theme_draws_the_text() {
    for family in &FAMILIES {
        in_family(
            family,
            "each_family_set_in_the_theme_draws_the_text",
            || {
                let (_, faces) = drawn(text_at(SAMPLE, 13).into());
                assert_eq!(families_of(&faces), [family.name]);
            },
        );
    }
}

// A family that is not installed is drawn by a fallback face, so the
// helper fails, and its message names the package to install.
#[test]
fn a_family_that_is_not_installed_fails_and_names_its_package() {
    const MISSING: (&str, &str) = ("Sundog Missing Sans", "fonts-sundog-missing");
    const TEST: &str = "a_family_that_is_not_installed_fails_and_names_its_package";
    let missing = Family {
        name: MISSING.0,
        package: MISSING.1,
    };
    if std::env::var(FAMILY_VAR).is_ok() {
        in_family(&missing, TEST, || {});
        return;
    }
    let output = run_alone(&missing, TEST).expect_err("the helper passes without its family");
    assert!(
        output.contains("install the package fonts-sundog-missing"),
        "{output}"
    );
}

// In each family, a text of 11 to 15 px in each weight that the view asks
// for stands on the larger of 21 px and the own line of the faces that the
// layout drew, both as the view computes it and as the text is laid out.
// In the test font that is 21 px at every size; the second family's own
// line is taller at 14 and 15 px. A weight that the family lacks is drawn
// by another face, whose line it takes.
#[test]
fn a_body_text_stands_on_21_px_or_the_line_of_its_faces() {
    for (index, family) in FAMILIES.iter().enumerate() {
        in_family(
            family,
            "a_body_text_stands_on_21_px_or_the_line_of_its_faces",
            || {
                let fonts = [
                    cosmic::font::default(),
                    cosmic::font::bold(),
                    cosmic::font::semibold(),
                    cosmic::font::light(),
                ];
                for size in 11..=15 {
                    for font in fonts {
                        let (node, faces) = drawn(text_in(SAMPLE, size, font).into());
                        let expected = own_line(&faces, size).max(21.0);
                        assert_close(line_for(SAMPLE, size, font), expected);
                        assert_close(node.size().height, expected);
                        if index == 0 {
                            assert_close(expected, 21.0);
                        } else if size >= 14 {
                            assert!(expected > 21.5, "{size} px: {expected} px");
                        }
                    }
                }
            },
        );
    }
}

// A letter that the test font lacks is drawn by a face of the second
// family, whose line is taller: the text takes that line, and a text of
// three lines whose second line alone holds the letter has all three
// lines that tall.
#[test]
fn a_fallback_face_gives_its_taller_line_to_every_line_of_the_text() {
    in_family(
        &FAMILIES[0],
        "a_fallback_face_gives_its_taller_line_to_every_line_of_the_text",
        || {
            let text = format!("{SAMPLE} {FALLBACK_LETTER}");
            let (node, faces) = drawn(text_at(text.clone(), 15).into());
            assert_eq!(families_of(&faces), [FAMILIES[0].name, FAMILIES[1].name]);
            let expected = own_line(&faces, 15).max(21.0);
            assert!(expected > 21.5, "{expected} px");
            assert_close(line_for(&text, 15, cosmic::font::default()), expected);
            assert_close(node.size().height, expected);

            let three = format!("{SAMPLE}\n{text}\n{SAMPLE}");
            let (node, _) = drawn(text_at(three, 15).into());
            assert_close(node.size().height, 3.0 * expected);
        },
    );
}

// A text above 15 px, here 17 px bold, keeps 1.3 times its size while the
// own line of its faces is at most 1.4 times the size, as in the test
// font, and takes that own line when it is taller, as in the second
// family.
#[test]
fn a_larger_text_keeps_1_3_times_its_size_unless_its_faces_are_taller() {
    for (index, family) in FAMILIES.iter().enumerate() {
        in_family(
            family,
            "a_larger_text_keeps_1_3_times_its_size_unless_its_faces_are_taller",
            || {
                let bold = cosmic::font::bold();
                let (node, faces) = drawn(text_in(SAMPLE, 17, bold).into());
                let own = own_line(&faces, 17);
                let expected = if own > 17.0 * LARGE_LINE_ROOM {
                    own
                } else {
                    17.0 * LARGE_LINE
                };
                assert_close(line_for(SAMPLE, 17, bold), expected);
                assert_close(node.size().height, expected);
                if index == 0 {
                    assert_close(expected, 22.1);
                } else {
                    assert!(own > 17.0 * LARGE_LINE_ROOM, "{own} px");
                }
            },
        );
    }
}

// In each family a menu button's label stands on the larger of 20 px and
// the own line of its faces at 14 px, and the top row of the settings and
// About pages is the larger of 40 px, the `Back` button with its padding
// and the title, each on its measured line.
#[test]
fn the_menu_label_and_the_top_row_take_their_measured_lines() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "the_menu_label_and_the_top_row_take_their_measured_lines",
            || {
                for label in forecast::menu_labels() {
                    let (_, faces) = drawn(widget::text::body(label.as_str()).size(14).into());
                    assert_close(menu_line(&label), own_line(&faces, 14).max(20.0));
                }
                let (back, _) = drawn(text_at(popup::BACK, 14).into());
                let back = back.size().height + 2.0 * 5.0;
                for title in [popup::SETTINGS, popup::ABOUT_TITLE] {
                    let (node, _) = drawn(text_in(title, 15, cosmic::font::bold()).into());
                    let expected = 40.0_f32.max(back).max(node.size().height);
                    assert_close(top_row_height(title), expected);
                }
            },
        );
    }
}

// In each family both forms of the source line under the tiles, plain and
// with its link, are one line on the body line of the view's function,
// which is 21 px at 11 px in both families.
#[test]
fn the_source_line_stands_on_the_body_line_in_each_family() {
    for family in &FAMILIES {
        in_family(
            family,
            "the_source_line_stands_on_the_body_line_in_each_family",
            || {
                let source = "Data from the forecast service";
                let font = cosmic::font::default();
                for link in [None, Some(("forecast service", "https://example.invalid/"))] {
                    let (node, faces) = drawn(source_text(source, link));
                    let expected = own_line(&faces, SOURCE_SIZE).max(21.0);
                    assert_close(line_for(source, SOURCE_SIZE, font), expected);
                    assert_close(node.size().height, expected);
                    assert_close(expected, 21.0);
                }
            },
        );
    }
}

/// The Denver forecast page, as the popup first shows it, with times on
/// `clock`.
fn denver_on(clock: texts::Clock) -> crate::popup::ForecastView {
    let model = crate::provider::sample_model();
    let zone = texts::place_zone(model.time_zone.as_deref(), None);
    popup::forecast_view(&popup::Inputs {
        model: Some(&model),
        zone: &zone,
        clock,
        ..crate::test_inputs::page_inputs(model.now)
    })
}

/// The width of `text` at `size` in `font` as the layout of a text of the
/// view measures it.
fn laid_width(text: &str, size: u16, font: cosmic::font::Font) -> f32 {
    drawn(text_in(text, size, font).into()).0.size().width
}

/// Each text of `element`, laid out at `width` with the measuring
/// renderer, with the rectangle it is drawn in, after the strip of the
/// hours, if the element holds it, was scrolled to `strip_x`; and how far
/// the strip stands scrolled.
fn texts_laid_out(
    element: Element<'_, Message>,
    width: f32,
    strip_x: f32,
) -> (Vec<(String, Rectangle)>, f32) {
    use cosmic::iced::core::widget::operation;
    use cosmic::iced::runtime::user_interface::Cache;

    let room = Size::new(width, 100_000.0);
    let mut page = TestPage::with_renderer(element, room, Cache::default(), measuring_renderer());
    let mut scroll = operation::scrollable::scroll_to(
        hours::HOURS_STRIP.clone(),
        operation::scrollable::AbsoluteOffset {
            x: Some(strip_x),
            y: None,
        },
    );
    page.operate(&mut scroll);
    let found = page.walk();
    let strip = found.scrollable(&hours::HOURS_STRIP);
    let offset = strip.map_or(0.0, |strip| strip.offset.x);
    (found.texts, offset)
}

/// The rectangle of the first text of `texts` that is `text` and takes
/// room in the layout.
fn bounds_of(texts: &[(String, Rectangle)], text: &str) -> Rectangle {
    texts
        .iter()
        .find(|(drawn, bounds)| drawn == text && bounds.width > 0.0)
        .unwrap_or_else(|| panic!("{text:?} is not laid out"))
        .1
}

// Given measures, each size of the popup that holds a text is its least
// value while the measure fits in it and grows with a larger measure: the
// popup's width with the row of the days and the menu, an hour column, the
// open source list up to the content of its card, the most height of the
// popup, and the top row of the settings and About pages.
#[test]
fn each_size_keeps_its_least_value_and_grows_with_its_measure() {
    assert_close(forecast::popup_width_for(66.0, 151.0), 480.0);
    assert_close(forecast::popup_width_for(90.0, 151.0), 546.0);
    assert_close(forecast::popup_width_for(66.0, 240.0), 520.0);
    assert_close(forecast::hour_column_for(36.0), 52.0);
    assert_close(forecast::hour_column_for(40.0), 56.0);
    assert_close(settings_ui::source_menu_width_for(200.0, 416.0), 280.0);
    assert_close(settings_ui::source_menu_width_for(300.0, 416.0), 324.0);
    assert_close(settings_ui::source_menu_width_for(500.0, 416.0), 416.0);
    assert_close(applet_window::popup_cap(Some(812.8)), 816.0);
    assert_close(applet_window::popup_cap(Some(860.0)), 860.0);
    assert_close(applet_window::popup_cap(None), 816.0);
    assert_close(settings_ui::top_row_for(32.0), 40.0);
    assert_close(settings_ui::top_row_for(44.0), 44.0);
}

// The least sizes of the popup that hold a text are named constants with
// the values that the default font was judged with, and each is only the
// floor of its size: with no measure the size is the constant, and with a
// measure above it the size follows the measure.
#[test]
fn each_least_size_is_a_named_floor_under_its_measure() {
    assert_eq!(forecast::HOUR_COLUMN, 52.0);
    assert_eq!(applet_window::POPUP_WIDTH, 480.0);
    assert_eq!(applet_window::POPUP_MAX_HEIGHT, 816.0);
    assert_eq!(measure::BODY_LINE, 21.0);
    assert_eq!(forecast::MENU_LINE, 20.0);
    assert_eq!(settings_ui::TOP_ROW, 40.0);
    assert_eq!(settings_ui::SOURCE_MENU_WIDTH, 280.0);

    assert_eq!(forecast::popup_width_for(0.0, 0.0), 480.0);
    assert_eq!(forecast::hour_column_for(0.0), 52.0);
    assert_eq!(settings_ui::source_menu_width_for(0.0, 416.0), 280.0);
    assert_eq!(applet_window::popup_cap(Some(0.0)), 816.0);
    assert_eq!(settings_ui::top_row_for(0.0), 40.0);
    assert!(forecast::popup_width_for(200.0, 0.0) > 480.0);
    assert!(forecast::hour_column_for(100.0) > 52.0);
    assert!(settings_ui::source_menu_width_for(400.0, 416.0) > 280.0);
    assert!(applet_window::popup_cap(Some(900.0)) > 816.0);
    assert!(settings_ui::top_row_for(50.0) > 40.0);
}

// In each family, on the 12-hour and the 24-hour clock, every hour column
// of the Denver strip has the one width of its widest text with 8 px at
// each side, or 52 px when that is wider: the times of the clock, `Now`
// and the weekdays in the regular and the bold weight, and the
// temperatures and chances of all its columns, each measured as the view
// lays it out. The width is the same with an hour selected and with the
// strip scrolled to either end. A selected column of `12 AM` has 8 px at
// each side of its bold time, and in the test font that column is wider
// than 52 px. A temperature or a chance wider than every other text, in a
// column that the strip does not show at its start, decides the width
// alone.
#[test]
fn every_hour_column_holds_its_widest_text_on_either_clock() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "every_hour_column_holds_its_widest_text_on_either_clock",
            || {
                let (regular, bold) = (cosmic::font::default(), cosmic::font::bold());
                for clock in [texts::Clock::Twelve, texts::Clock::TwentyFour] {
                    let shown = denver_on(clock);
                    let mut widest = 0.0_f32;
                    for time in popup::strip_times(clock) {
                        for font in [regular, bold] {
                            widest = widest.max(laid_width(&time, 12, font));
                        }
                    }
                    for hour in &shown.hourly {
                        widest = widest.max(laid_width(&hour.temperature, 14, bold));
                        if let Some(chance) = &hour.precipitation {
                            let semibold = cosmic::font::semibold();
                            widest = widest.max(laid_width(chance, 11, semibold));
                        }
                    }
                    let expected = (widest + 16.0).max(52.0);
                    let width = forecast::hour_column_width(&shown);
                    assert_close(width, expected);

                    let mut selected = shown.clone();
                    selected.hourly[2].selected = true;
                    assert_close(forecast::hour_column_width(&selected), expected);

                    for strip_x in [0.0, 100_000.0] {
                        let card = forecast::hours_card(&shown);
                        let (texts, strip) = texts_laid_out(card, CONTENT_WIDTH, strip_x);
                        if strip_x > 0.0 {
                            assert!(strip > 0.0, "the strip did not scroll");
                        }
                        let mut centres = Vec::new();
                        let mut rest = texts.as_slice();
                        for hour in &shown.hourly {
                            let at = rest
                                .iter()
                                .position(|(text, b)| *text == hour.time && b.width > 0.0)
                                .unwrap_or_else(|| panic!("{} is not laid out", hour.time));
                            centres.push(rest[at].1.center_x());
                            rest = &rest[at + 1..];
                        }
                        for pair in centres.windows(2) {
                            assert_close(pair[1] - pair[0], expected + forecast::HOUR_GAP);
                        }
                    }

                    if clock == texts::Clock::Twelve {
                        let twelve = HourView {
                            time: "12 AM".to_owned(),
                            day_start: false,
                            selected: true,
                            ..shown.hourly[2].clone()
                        };
                        let (texts, _) =
                            texts_laid_out(hours::hour_button(&twelve, width), width, 0.0);
                        let time = bounds_of(&texts, "12 AM");
                        assert_close(time.width, laid_width("12 AM", 12, bold));
                        assert_close(time.x, 8.0);
                        assert_close(width - time.x - time.width, 8.0);
                        if family.name == FAMILIES[0].name {
                            assert!(laid_width("12 AM", 12, regular) > 36.0);
                            assert!(width > 52.0, "{width}");
                        }
                    }

                    // A temperature, and then a chance, far wider than
                    // every other text of the strip, in the 20th column,
                    // which the strip does not show at its start: the
                    // column width is that text with 8 px at each side,
                    // because the strip must not change its width when it
                    // scrolls that column into view.
                    let semibold = cosmic::font::semibold();
                    let temperature = "-1000000000°";
                    let wide = laid_width(temperature, 14, bold);
                    assert!(wide > widest + 16.0, "{wide} {widest}");
                    let mut far = shown.clone();
                    far.hourly[19].temperature = temperature.to_owned();
                    assert_close(forecast::hour_column_width(&far), wide + 16.0);

                    let chance = "1000000000000%";
                    let wide = laid_width(chance, 11, semibold);
                    assert!(wide > widest + 16.0, "{wide} {widest}");
                    let mut far = shown.clone();
                    far.hourly[19].precipitation = Some(chance.to_owned());
                    assert_close(forecast::hour_column_width(&far), wide + 16.0);
                }
            },
        );
    }
}

// In each family the popup is as wide as the larger of 480 px, the row of
// the five Denver days and the menu, each from its texts as the view lays
// them out: a day column as wide as its widest text, five of them 8 px
// apart inside the card's and the page's padding, and two menu buttons of
// the glyph, its gap, the widest label and the theme's side padding, 8 px
// apart inside the page's padding. At that width every text of a day lies
// inside its column.
#[test]
fn the_popup_is_as_wide_as_its_row_of_days_and_its_menu() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "the_popup_is_as_wide_as_its_row_of_days_and_its_menu",
            || {
                let (regular, bold) = (cosmic::font::default(), cosmic::font::bold());
                let shown = denver_on(texts::Clock::Twelve);
                let column = shown
                    .daily
                    .iter()
                    .map(|day| {
                        let chance = day.precipitation.as_deref().unwrap_or_default();
                        laid_width(&day.day, 12, bold)
                            .max(
                                laid_width(&day.high, 15, bold)
                                    + 4.0
                                    + laid_width(&day.low, 13, regular),
                            )
                            .max(laid_width(chance, 11, cosmic::font::semibold()))
                    })
                    .fold(0.0, f32::max);
                let label = forecast::menu_labels()
                    .iter()
                    .map(|label| laid_width(label, 14, regular))
                    .fold(0.0, f32::max);
                let side = f32::from(cosmic::theme::spacing().space_s);
                let button = 16.0 + 8.0 + label + 2.0 * side;
                let expected = 480.0_f32
                    .max(5.0 * column + 4.0 * 8.0 + 32.0 + 32.0)
                    .max(2.0 * button + 8.0 + 32.0);
                let width = forecast::popup_width(&shown);
                assert_close(width, expected);

                let row = width - 2.0 * POPUP_PADDING - 2.0 * forecast::CARD_PADDING;
                let day = (row - 4.0 * forecast::DAY_GAP) / 5.0;
                let (texts, _) = texts_laid_out(forecast::days_row(&shown.daily), row, 0.0);
                let laid: Vec<_> = texts.iter().filter(|(_, b)| b.width > 0.0).collect();
                assert!(laid.len() >= 15, "{laid:?}");
                for (text, bounds) in laid {
                    let index = (bounds.center_x() / (day + forecast::DAY_GAP)).floor();
                    let left = index * (day + forecast::DAY_GAP);
                    assert!(bounds.x >= left - 0.5, "{text} {bounds:?} {left}");
                    assert!(
                        bounds.x + bounds.width <= left + day + 0.5,
                        "{text} {bounds:?}"
                    );
                }
            },
        );
    }
}

// In each family the open source list of Denver is as wide as its widest
// name at 13 px, in semibold for the chosen source, with 12 px at each
// side, or 280 px when that is wider, and each name stands on one line
// 12 px from the list's left edge with at least 12 px to its right edge.
#[test]
fn the_source_list_holds_each_name_on_one_line() {
    crate::i18n::testing::english();
    for family in &FAMILIES {
        in_family(
            family,
            "the_source_list_holds_each_name_on_one_line",
            || {
                let denver = crate::config::PlaceEntry {
                    name: Some("Denver".to_owned()),
                    latitude: 39.74,
                    longitude: -104.99,
                    source: None,
                    area: crate::provider::Area::Inside,
                };
                let list = crate::settings::source_list(&denver, true, true);
                assert!(list.entries.len() >= 2, "{:?}", list.entries);
                let font_of = |chosen: bool| {
                    if chosen {
                        cosmic::font::semibold()
                    } else {
                        cosmic::font::default()
                    }
                };
                let widest = list
                    .entries
                    .iter()
                    .map(|entry| laid_width(entry.name, 13, font_of(entry.chosen)))
                    .fold(0.0, f32::max);
                let expected = (widest + 24.0).clamp(280.0, 416.0);
                let width = settings_ui::source_menu_width(&list.entries);
                assert_close(width, expected);

                let menu = settings_ui::source_menu(0, &list.entries);
                let (texts, _) = texts_laid_out(menu, CONTENT_WIDTH, 0.0);
                for entry in &list.entries {
                    let name = bounds_of(&texts, entry.name);
                    let font = font_of(entry.chosen);
                    assert_close(name.x, 12.0);
                    assert!(name.x + name.width <= width - 12.0 + 0.5, "{name:?}");
                    let one_line = measure::bare_text(entry.name, 13, font);
                    assert_close(name.height, drawn(one_line.into()).0.size().height);
                }
            },
        );
    }
}

/// A title of 60 letters in eleven words, too long for one line beside the
/// chip of an alert card.
const LONG_TITLE: &str = "Coastal Flood Warning and High Surf Advisory for the Northwest Beaches";

/// A severe and a moderate alert card, with the chip texts and the tints
/// of those levels, on a card of the recorded alerts.
fn mixed_cards() -> Vec<crate::popup::AlertCard> {
    let base = tests::page_with_alerts(None).alerts.cards[0].clone();
    [
        ("Severity: Severe", crate::popup::Tint::Destructive),
        ("Severity: Moderate", crate::popup::Tint::Warning),
    ]
    .map(|(level, tint)| crate::popup::AlertCard {
        level: level.to_owned(),
        tint,
        ..base.clone()
    })
    .into()
}

// In each family, a severe card with a title of 60 letters and a moderate
// card, each laid out at the card's width of 416 px: the chip is as wide
// as its whole text at 11 px bold with 8 px at each side, the title takes
// the content of the card less the triangle and its gap, the gap before
// the chip and the chip, and the long title, wider than that on one
// line, wraps within it.
#[test]
fn the_chip_takes_its_text_and_the_title_the_rest_of_the_line() {
    for family in &FAMILIES {
        in_family(
            family,
            "the_chip_takes_its_text_and_the_title_the_rest_of_the_line",
            || {
                let bold = cosmic::font::bold();
                let cards = mixed_cards();
                for level in ["Severity: Severe", "Severity: Moderate"] {
                    let card = cards.iter().find(|card| card.level == level).unwrap();
                    let long = crate::popup::AlertCard {
                        title: LONG_TITLE.to_owned(),
                        ..card.clone()
                    };
                    let (texts, _) = texts_laid_out(alerts::alert_card(&long), 416.0, 0.0);
                    let chip_text = bounds_of(&texts, level);
                    let chip = laid_width(level, 11, bold) + 2.0 * 8.0;
                    assert_close(chip_text.width + 2.0 * 8.0, chip);
                    // The card's inset, its padding and its border, is the
                    // same at both sides and ends 26 px before the title.
                    let title = bounds_of(&texts, LONG_TITLE);
                    let inset = title.x - 26.0;
                    assert!(inset >= alerts::CARD_PADDING_X, "{title:?}");
                    let room = 416.0 - 2.0 * inset - 26.0 - 8.0 - chip;
                    assert_close(title.width, room);
                    assert!(laid_width(LONG_TITLE, 15, bold) > room);
                    let one_line = drawn(widget::text::body(LONG_TITLE).size(15).font(bold).into());
                    assert!(title.height > 1.5 * one_line.0.size().height, "{title:?}");
                }
            },
        );
    }
}

// Given the widest word of its words, the note under the mark is 250 px
// while that word with 10 px at each side fits, as wide as that word and
// its sides when it does not, and never wider than the popup's content.
#[test]
fn the_note_under_the_mark_keeps_250_px_unless_a_word_needs_more() {
    assert_close(alerts::note_width_for(100.0, 448.0), 250.0);
    assert_close(alerts::note_width_for(300.0, 448.0), 320.0);
    assert_close(alerts::note_width_for(500.0, 448.0), 448.0);
    assert_eq!(alerts::NOTE_WIDTH, 250.0);
}

// In each family, the note under the mark of a place outside the alert
// service's area is 250 px wide and as tall as its padding and its words
// wrapped at 230 px; a note with a word of 40 letters, wider than 230 px
// at 12 px, is as wide as that word and 20 px, and no line of its words
// runs past its edge.
#[test]
fn the_note_under_the_mark_holds_its_words_in_each_family() {
    for family in &FAMILIES {
        in_family(
            family,
            "the_note_under_the_mark_holds_its_words_in_each_family",
            || {
                let others = crate::provider::SOURCES[1];
                let area = crate::provider::Area::Outside;
                let words = crate::provider::unsupported_statement(others, area, true);
                let (note, _) = drawn(alerts::no_alerts_note(words.clone(), CONTENT_WIDTH));
                assert_close(note.size().width, 250.0);
                let wrapped = widget::container(measure::bare_text(
                    words.clone(),
                    12,
                    cosmic::font::default(),
                ))
                .width(230.0);
                let (wrapped, _) = drawn(wrapped.into());
                assert_close(note.size().height, wrapped.size().height + 2.0 * 6.0);

                let word = "MOUNTAINWOMBATMOUNTAINWOMBATMOUNTAINWOMB";
                assert_eq!(word.len(), 40);
                let long = format!("Alerts are not given for {word} here.");
                let wide = laid_width(word, 12, cosmic::font::default());
                assert!(wide > 230.0, "{wide}");
                let (note, _) = drawn(alerts::no_alerts_note(long.clone(), CONTENT_WIDTH));
                assert_close(note.size().width, wide + 20.0);
                let (texts, _) = texts_laid_out(
                    alerts::no_alerts_note(long.clone(), CONTENT_WIDTH),
                    1_000.0,
                    0.0,
                );
                let text = bounds_of(&texts, &long);
                assert!(text.x >= 10.0 - 0.5, "{text:?}");
                assert!(
                    text.x + text.width <= note.size().width - 10.0 + 0.5,
                    "{text:?}"
                );
            },
        );
    }
}

/// The height of the line of `text` at `size` in `font` where `element`
/// lays it out on one line, and the tallest own line of the faces that
/// draw that text.
fn line_and_own_line(
    element: Element<'_, Message>,
    text: &str,
    size: u16,
    font: cosmic::font::Font,
) -> (f32, f32) {
    let (texts, _) = texts_laid_out(element, CONTENT_WIDTH, 0.0);
    let (_, faces) = drawn(widget::text(text.to_owned()).size(size).font(font).into());
    (bounds_of(&texts, text).height, own_line(&faces, size))
}

// In each family, in the layout of the popup: the version line of the
// About page at 14 px and the title of an alert card at 15 px bold, which
// libcosmic set on a fixed 21 px line, stand on the larger of 21 px and
// the own line of their faces; that is 21 px in the test font and taller
// in the second family. The note under the mark at 12 px, the toolkit's
// own text, keeps 1.3 times its size (15.6 px) while its faces' own line
// is at most 1.4 times the size, as in the test font, and takes that own
// line when it is taller, as in the second family.
#[test]
fn the_texts_of_the_about_page_and_the_alerts_take_their_measured_lines() {
    for (index, family) in FAMILIES.iter().enumerate() {
        in_family(
            family,
            "the_texts_of_the_about_page_and_the_alerts_take_their_measured_lines",
            || {
                let about = crate::about::tests::view_of("flatpak-in-use");
                let version = about.version.clone();
                let (line, own) = line_and_own_line(
                    about_ui::about_body(about).into(),
                    &version,
                    14,
                    cosmic::font::default(),
                );
                assert_close(line, own.max(21.0));

                let title = "Wind Advisory";
                let card = crate::popup::AlertCard {
                    title: title.to_owned(),
                    ..mixed_cards()[0].clone()
                };
                let bold = cosmic::font::bold();
                let (title_line, title_own) =
                    line_and_own_line(alerts::alert_card(&card), title, 15, bold);
                assert_close(title_line, title_own.max(21.0));

                let words = "No alerts here.";
                let (note_line, note_own) = line_and_own_line(
                    alerts::no_alerts_note(words.to_owned(), CONTENT_WIDTH),
                    words,
                    12,
                    cosmic::font::default(),
                );
                if index == 0 {
                    assert_close(line, 21.0);
                    assert_close(title_line, 21.0);
                    assert!(note_own <= 12.0 * LARGE_LINE_ROOM, "{note_own} px");
                    assert_close(note_line, 12.0 * LARGE_LINE);
                } else {
                    assert!(line > 21.5, "{line} px");
                    assert!(title_line > 21.5, "{title_line} px");
                    assert!(note_own > 12.0 * LARGE_LINE_ROOM + 0.5, "{note_own} px");
                    assert_close(note_line, note_own);
                }
            },
        );
    }
}
