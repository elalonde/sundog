//! Tests of the forecast page as it is drawn with the card of the hours:
//! that the body holds the conditions, the hours and the days in that
//! order, that the hours are drawn in their own card and nowhere else, that
//! the first hour of a new day is marked in the accent colour with a line
//! at its left edge, that the strip's scroll bar has a row of its own under
//! the hours, and that the popup's largest height lets the page with
//! no alert fit while a page with an alert card stops there and scrolls.

use super::font_tests::{FAMILIES, assert_close, in_family, measured_in};
use super::forecast::SCROLLBAR_GAP;
use super::forecast::{
    BodyPart, CHANCE_COLOUR, DAY_MARK_LINE, HOUR_COLUMN, HOUR_GAP, body_line, body_parts,
    conditions_card, hour_column, hour_column_width, hours_card,
};
use super::test_page::{
    TestPage, card_room, drag_events, key_event, middle_of, press_events, send, texts_at, words,
};
use super::tests::{
    CONTENT_WIDTH, colours_in, denver_page, layout_in, layout_under, page_with_alerts,
};
use super::*;
use crate::applet::alerts::tests::texts_in;
use crate::popup::{ForecastView, HourView};
use crate::test_inputs::page_inputs;
use crate::test_values::{Fields, error_of};
use cosmic::iced::core::{Background, Point};
use cosmic::iced::font::Weight;

/// The forecast page of one expected forecast file of version 0.2, such as
/// `london-fahrenheit`, from the model, the moment, the place and the last
/// failed round that the file names. Only the Fahrenheit files with the
/// 12-hour clock are read here.
fn page_of_case(case: &str) -> ForecastView {
    page_of_case_with(case, popup::Expansions::default())
}

/// The forecast page of [`page_of_case`] with the day and the hour of
/// `expansions` pressed and selected.
fn page_of_case_with(case: &str, expansions: popup::Expansions) -> ForecastView {
    let file = crate::testing::v02::expected(&format!("expected/forecast/{case}.json"));
    let input = &file["input"];
    assert_eq!(input["unit"], "fahrenheit", "{case}");
    assert_eq!(input["clock"], "12", "{case}");
    let model = match input.text("model") {
        "denver/model.json" => crate::provider::sample_model(),
        "om/london/model.json" => {
            crate::provider::sample_model_with_own_words("om/london/forecast")
        }
        other => panic!("no model for {other}"),
    };
    let error = error_of(&input["last_error"]);
    let zone = popup::place_zone(model.time_zone.as_deref(), None);
    popup::forecast_view(&popup::Inputs {
        model: Some(&model),
        refresh_minutes: input.whole("refresh_minutes") as u32,
        place_name: input["place_name"].as_str(),
        place: input["place"].as_str(),
        error: error.as_ref(),
        zone: &zone,
        expansions,
        ..page_inputs(input.time("now"))
    })
}

/// The texts of a drawn element, in the order of the widget tree. The
/// words of a tooltip that does not show are in the tree too, but the
/// layout never reaches them, so they take no room at all, while even an
/// empty text that is laid out takes the height of its line; those are
/// left out.
fn drawn(element: Element<'static, Message>) -> Vec<String> {
    texts_in(element, CONTENT_WIDTH)
        .into_iter()
        .filter(|text| text.needs != Size::ZERO)
        .map(|text| text.content)
        .collect()
}

/// The first column of `shown` that starts a new day.
fn marked_column(shown: &ForecastView) -> &HourView {
    shown
        .hourly
        .iter()
        .find(|hour| hour.day_start)
        .expect("the next 24 hours cross a midnight")
}

/// The rectangles that `element`, laid out at most `width` wide, fills
/// with the accent colour of `theme`.
fn accent_fills(
    element: Element<'_, Message>,
    width: f32,
    theme: &cosmic::Theme,
) -> Vec<Rectangle> {
    use cosmic::iced::core::widget::Tree;
    use cosmic::iced::core::{Font, Pixels, layout::Layout, layout::Limits, mouse, renderer};

    let mut element = element;
    let mut tree = Tree::new(element.as_widget());
    let mut renderer = cosmic::Renderer::new(Font::default(), Pixels(14.0));
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let style = renderer::Style {
        icon_color: on_background(theme),
        text_color: on_background(theme),
        scale_factor: 1.0,
    };
    element.as_widget().draw(
        &tree,
        &mut renderer,
        theme,
        &style,
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(node.size()),
    );
    let accent = Background::Color(theme.cosmic().accent_color().into());
    let mut out = Vec::new();
    for layer in renderer.layers() {
        for (quad, background) in &layer.quads {
            if *background == accent {
                out.push(quad.bounds);
            }
        }
    }
    out
}

// The forecast page of the recorded Denver forecast, of London from the
// second forecast provider, and of Denver with five alerts has a body of
// the conditions
// card, then the hours card, then the card of the days, after the alerts
// when there are some; the page drawn says so too: the condition comes
// before the title `NEXT 24 HOURS`, which comes before every hour and
// before `5 DAYS`. A page with no forecast has no card of the hours.
#[test]
fn the_body_has_the_conditions_then_the_hours_then_the_days() {
    crate::i18n::testing::english();
    use BodyPart::{Alerts, Conditions, Days, Hours, Message as Note};

    let model = crate::provider::sample_model();
    let cases = [
        ("denver", denver_page()),
        ("london", page_of_case("london-fahrenheit")),
        ("alerts", page_with_alerts(Some(&model))),
    ];
    for (name, shown) in cases {
        let parts = body_parts(&shown);
        let alerts = usize::from(shown.alerts.shown);
        assert_eq!(parts[..alerts], [Alerts][..alerts], "{name}");
        assert_eq!(parts[alerts..], [Conditions, Hours, Days], "{name}");

        let texts = drawn(forecast::tests::forecast_page(shown.clone()));
        let at = |text: &str| texts.iter().position(|t| t == text);
        let condition = at(&shown.current.as_ref().unwrap().condition);
        let hours = at("NEXT 24 HOURS");
        let days = at("5 DAYS");
        assert!(condition.is_some() && hours.is_some(), "{name}: {texts:?}");
        assert!(condition < hours && hours < days, "{name}: {texts:?}");
        let first_hour = at(&shown.hourly[1].time);
        assert!(hours < first_hour && first_hour < days, "{name}: {texts:?}");
    }
    assert_eq!(
        body_line(&page_with_alerts(Some(&model))),
        "Alerts (5 active), conditions, hours, days"
    );
    assert_eq!(body_parts(&page_with_alerts(None)), [Alerts, Note]);
}

// Each hour is drawn once on the page, in the card of the hours, and
// never in the card of the current conditions: that card draws its hero
// row, tiles and source line alone, with no heading line, and a press
// anywhere on it sends nothing.
#[test]
fn the_hours_are_drawn_in_their_own_card_and_not_in_the_conditions() {
    for shown in [denver_page(), page_of_case("london-fahrenheit")] {
        let current = shown.current.clone().unwrap();
        let card = drawn(conditions_card(&current));
        let hours = drawn(hours_card(&shown));
        let page = drawn(forecast::tests::forecast_page(shown.clone()));
        // A weekday that marks a new day can also name a column of the
        // days, so only the times on the clock are counted on the page.
        for hour in shown.hourly[1..].iter().filter(|hour| !hour.day_start) {
            assert!(!card.contains(&hour.time), "{}: {card:?}", hour.time);
            assert!(hours.contains(&hour.time), "{}: {hours:?}", hour.time);
            let times = page.iter().filter(|text| **text == hour.time).count();
            assert_eq!(times, 1, "{}: {page:?}", hour.time);
        }
        assert!(!card.contains(&"NEXT 24 HOURS".to_owned()), "{card:?}");
        assert!(!card.contains(&popup::LESS.to_owned()), "{card:?}");

        let texts = texts_at(conditions_card(&current), card_room());
        for at in [middle_of(&texts, &current.condition), Point::new(3.0, 3.0)] {
            let sent = send(conditions_card(&current), card_room(), &press_events(at));
            assert_eq!(sent, Vec::<String>::new());
        }
    }
}

// The card of the hours of the Denver forecast has the heading line with
// the title of the view state in capitals and no button, then one column
// for each hour with its time, temperature and chance, in time order, the
// chance an empty text for an hour that has none. The columns are wider
// than the card, so the strip scrolls sideways. A press on a column sends
// that column's hour and nothing else, while a drag along the strip and a
// drag out of it send nothing.
// With no hour left the card holds the title and the note in place of the
// columns.
#[test]
fn the_hours_card_has_its_title_and_a_column_for_each_hour() {
    crate::i18n::testing::english();
    let shown = denver_page();
    let texts = drawn(hours_card(&shown));
    assert_eq!(texts[0], shown.hours_title.to_uppercase());
    assert_eq!(texts[0], "NEXT 24 HOURS");
    let mut expected = Vec::new();
    for hour in &shown.hourly {
        expected.push(hour.time.clone());
        expected.push(hour.temperature.clone());
        expected.push(hour.precipitation.clone().unwrap_or_default());
    }
    assert_eq!(texts[1..], expected);

    let hours = shown.hourly.len() as f32;
    let row = hours * HOUR_COLUMN + (hours - 1.0) * HOUR_GAP;
    assert!(row > CONTENT_WIDTH, "the columns fit without a scroll");
    let placed = texts_at(hours_card(&shown), card_room());
    let column = middle_of(&placed, &shown.hourly[1].time);
    let along = Point::new(column.x + 150.0, column.y);
    let below = Point::new(column.x, column.y + 400.0);
    assert_eq!(
        send(hours_card(&shown), card_room(), &press_events(column)),
        [format!("{:?}", Message::HourPressed(shown.hourly[1].start))]
    );
    for events in [drag_events(along, column), drag_events(column, below)] {
        assert_eq!(
            send(hours_card(&shown), card_room(), &events),
            Vec::<String>::new()
        );
    }
    let words_of_card = words(&placed);
    assert!(!words_of_card.contains(&popup::LESS), "{words_of_card:?}");

    let mut none_left = shown.clone();
    none_left.hourly.clear();
    none_left.hourly_note = Some(popup::NO_HOURLY.to_owned());
    assert_eq!(
        drawn(hours_card(&none_left)),
        ["NEXT 24 HOURS", popup::NO_HOURLY]
    );
}

// In the dark and the light theme, the column of the first hour of a new
// day in the Denver forecast draws its weekday and its temperature in the
// accent colour, the weekday bold, and a line of 1 px in the accent colour
// down its whole left edge, inside the width that every column of the
// strip has, measured from the texts a column can show; a
// chance in such a column keeps its blue. A column that is not marked,
// such as `Now`, has its texts in the text colour of the card it stands
// on, though its button's class would paint them in the accent colour, its
// time at the regular weight, and no line.
#[test]
fn the_first_hour_of_a_day_is_marked_in_the_accent_colour() {
    crate::i18n::testing::english();
    let shown = denver_page();
    let marked = HourView {
        precipitation: Some("40%".to_owned()),
        ..marked_column(&shown).clone()
    };
    let plain = shown.hourly[0].clone();
    assert!(!plain.day_start);
    assert_eq!(plain.time, popup::NOW);

    let width = hour_column_width(&shown);
    assert!(width >= HOUR_COLUMN, "{width}");
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let accent: Color = theme.cosmic().accent_color().into();
        let text = crate::applet::on_card(&theme);
        assert_ne!(accent, text);

        let (texts, _) = colours_in(hour_column(&marked), width, &theme);
        let expected = [
            (marked.time.clone(), accent),
            (marked.temperature.clone(), accent),
            ("40%".to_owned(), CHANCE_COLOUR),
        ];
        assert_eq!(texts, expected);
        let node = layout_in(hour_column(&marked), width);
        assert_eq!(node.bounds().width, width);
        let lines = accent_fills(hour_column(&marked), width, &theme);
        let edge = Rectangle {
            x: 0.0,
            y: 0.0,
            width: DAY_MARK_LINE,
            height: node.bounds().height,
        };
        assert_eq!(lines, [edge]);
        assert_eq!(DAY_MARK_LINE, 1.0);

        let (texts, _) = colours_in(hour_column(&plain), width, &theme);
        assert_eq!(texts[0], (plain.time.clone(), text));
        assert_eq!(texts[1], (plain.temperature.clone(), text));
        assert!(accent_fills(hour_column(&plain), width, &theme).is_empty());
        assert_eq!(layout_in(hour_column(&plain), width).bounds().width, width);
    }

    let weight = |hour: &HourView| texts_in(hour_column(hour), 1000.0)[0].font.weight;
    assert_eq!(weight(&marked), Weight::Bold);
    assert_eq!(weight(&plain), Weight::Normal);
}

// The strip of the hours as the card lays it out at the width of the
// popup's content: the scrollable's node, the columns inside it, and the
// whole card's height.
fn strip_layout(shown: &ForecastView) -> (Size, Size, f32) {
    let card = layout_in(hours_card(shown), CONTENT_WIDTH);
    let column = &card.children()[0];
    let strip = &column.children()[1];
    let columns = &strip.children()[0];
    (strip.size(), columns.size(), card.size().height)
}

/// The line that `text` stands on in the layout of the popup, measured
/// apart from the view's own rule: the larger of 21 px and the own line of
/// the faces that draw the text alone at its size and in its font. An
/// empty text, such as the chance of an hour with none, draws no glyph and
/// keeps the line of a space.
fn measured_body_line(text: &crate::applet::alerts::tests::Drawn) -> f32 {
    use super::font_tests::{drawn, own_line};
    let size = text.size as u16;
    assert!(size <= 15, "{} is not a body text", text.content);
    let content = if text.content.is_empty() {
        " ".to_owned()
    } else {
        text.content.clone()
    };
    let alone = widget::text(content).size(size).font(text.font);
    own_line(&drawn(alone.into()).1, size).max(21.0)
}

// In each family of the tests, the 24 hours of the recorded Denver
// forecast are wider than the card, so the strip scrolls and its bar takes
// a row of its own under the columns. A column is its time, its
// temperature and its chance, each on its measured line, with 4 px, the
// icon of 28 px and 4 px between them; that is 99 px in the test font and
// taller in the second family. The scrollable is 12 px taller than its
// columns, the gap of 4 px and the bar's 8 px, so the bar never covers the
// chance line at the bottom of the columns. The card is its padding of
// 16 px at the top and the bottom, the measured line of its heading, 8 px
// and the scrollable. The last hours of a forecast that fit the card, as
// many as its columns of the measured width leave room for, have no bar
// and take no room for one: the scrollable is as tall as its columns and
// the card is 12 px shorter.
#[test]
fn the_strip_scroll_bar_has_a_row_of_its_own_under_the_hours() {
    for (index, family) in FAMILIES.iter().enumerate() {
        in_family(
            family,
            "applet::hours_tests::the_strip_scroll_bar_has_a_row_of_its_own_under_the_hours",
            || {
                let shown = page_of_case("denver-fahrenheit");
                assert!(shown.hourly.len() >= 24, "{}", shown.hourly.len());
                let hour = &shown.hourly[0];
                let texts = texts_in(hour_column(hour), 1000.0);
                let words: Vec<&str> = texts.iter().map(|text| text.content.as_str()).collect();
                let chance = hour.precipitation.clone().unwrap_or_default();
                assert_eq!(words[..3], [&hour.time, &hour.temperature, &chance]);
                let lines: f32 = texts[..3].iter().map(measured_body_line).sum();
                let column = lines + 4.0 + 28.0 + 4.0;
                // The heading is drawn in capitals.
                let card_texts = texts_in(hours_card(&shown), CONTENT_WIDTH);
                let heading = &card_texts[0];
                assert_eq!(heading.content, shown.hours_title.to_uppercase());
                let above = 2.0 * forecast::CARD_PADDING + measured_body_line(heading) + 8.0;
                if index == 0 {
                    assert_close(column, 99.0);
                } else {
                    assert!(column > 99.5, "{column} px");
                }

                let (strip, columns, card) = strip_layout(&shown);
                assert!(columns.width > CONTENT_WIDTH, "{columns:?}");
                assert_close(columns.height, column);
                assert_close(strip.height, column + forecast::SCROLLBAR_GAP + 8.0);
                assert_close(card, above + strip.height);

                let mut short = shown.clone();
                let room = CONTENT_WIDTH - 2.0 * forecast::CARD_PADDING;
                let step = hour_column_width(&shown) + HOUR_GAP;
                short.hourly.truncate(((room + HOUR_GAP) / step) as usize);
                let (strip, columns, card) = strip_layout(&short);
                assert!(columns.width <= CONTENT_WIDTH, "{columns:?}");
                assert_close(strip.height, columns.height);
                assert_close(strip.height, column);
                assert_close(card, above + column);
            },
        );
    }
}

/// The forecast page `shown` drawn whole in the popup's width for it, with
/// no most height, and the popup's padding: the height that the popup's
/// most height is expected to follow.
pub(super) fn whole_height(shown: &ForecastView) -> f32 {
    let width = forecast::popup_width(shown) - 2.0 * POPUP_PADDING;
    let page = forecast::forecast_page_with(shown.clone(), MarkNote::START, 0.0, f32::INFINITY);
    layout_in(page, width).size().height + 2.0 * POPUP_PADDING
}

/// The forecast page `shown` in the popup that is drawn for it: the
/// popup's most height, the popup's height, and whether the page's body
/// scrolls, which it does when its content is taller than its view. It
/// checks that the header starts at the top of the page and that the menu,
/// when the page shows it, ends within the popup, so that a page that
/// scrolls keeps both in view.
pub(super) fn in_popup(shown: &ForecastView) -> (f32, f32, bool) {
    let width = forecast::popup_width(shown) - 2.0 * POPUP_PADDING;
    let cap = forecast::tests::cap_of(shown);
    let page = forecast::tests::forecast_page(shown.clone());
    let node = layout_under(page, width, cap);
    let above_menu = &node.children()[0].children()[0];
    let header = above_menu.children()[0].bounds();
    let body = &above_menu.children()[1];
    let content = &body.children()[0];
    let scrolls = content.size().height > body.size().height + 0.5;
    assert_eq!(header.y, 0.0, "{header:?}");
    let menu = node.children()[1].bounds();
    if shown.menu {
        assert!(menu.height > 0.0, "no menu is laid out");
    }
    assert!(
        menu.y + menu.height <= cap - 2.0 * POPUP_PADDING + 0.5,
        "the menu ends past the popup: {menu:?}, {cap} px"
    );
    (cap, node.size().height + 2.0 * POPUP_PADDING, scrolls)
}

/// A place name of 62 characters, which wraps onto two lines or more at
/// the width of the place line in both families of the tests.
pub(super) const LONG_PLACE: &str =
    "Llanfair Pwllgwyngyll, Isle of Anglesey, Wales, United Kingdom";

/// The forecast page `shown` with every text that the tests of the
/// families draw over the others: the menu, and the alert cards when the
/// page has them.
fn with_menu(shown: &ForecastView) -> ForecastView {
    let mut shown = shown.clone();
    shown.menu = true;
    shown
}

// In each family of the tests, the popup's most height is computed from
// that family's layout: the recorded Denver page drawn whole with the
// warning line of a failed round under its place, or 816 px when that is
// shorter. The Denver page, and the later Denver page whose header has
// that warning line, each with the row of the strip's scroll bar under
// its hours, are no taller than it, so their bodies do not scroll. The
// Denver page with five alert cards stops at the most height of its page
// without them and scrolls. The Denver page with a place name of 62
// characters, which wraps, keeps the most height of the Denver page, and
// its body scrolls exactly when the page drawn whole is taller than that.
// Every page keeps its header at the top and its menu within the popup.
// In the second family, whose lines are taller, the most height is that
// of the page with the warning line, past 816 px.
#[test]
fn the_page_with_the_hours_and_no_alert_fits_and_one_with_alerts_stops() {
    crate::i18n::testing::english();
    for (index, family) in FAMILIES.iter().enumerate() {
        in_family(
            family,
            "applet::hours_tests::the_page_with_the_hours_and_no_alert_fits_and_one_with_alerts_stops",
            || {
                let least = crate::window::popup_cap(None);
                let denver = with_menu(&page_of_case("denver-fahrenheit"));
                let later = with_menu(&page_of_case("denver-later-fahrenheit"));
                assert!(denver.header.warning.is_none());
                assert!(later.header.warning.is_some());
                let with_warning = |shown: &ForecastView| {
                    let mut shown = shown.clone();
                    shown.alerts.shown = false;
                    if shown.header.warning.is_none() {
                        shown.header.warning = later.header.warning.clone();
                    }
                    shown
                };
                for (name, shown) in [("denver", &denver), ("later", &later)] {
                    let (strip, columns, _) = strip_layout(shown);
                    assert_close(strip.height - columns.height, SCROLLBAR_GAP + 8.0);
                    let expected = whole_height(&with_warning(shown)).max(least);
                    let (cap, height, scrolls) = in_popup(shown);
                    assert_close(cap, expected);
                    assert!(height <= cap + 0.5, "{name}: {height} over {cap}");
                    assert!(!scrolls, "{name} scrolls");
                    if index > 0 {
                        assert!(cap > least, "{name}: {cap}");
                    }
                }

                let model = crate::provider::sample_model();
                let alerts = with_menu(&page_with_alerts(Some(&model)));
                assert!(alerts.alerts.shown);
                let expected = whole_height(&with_warning(&alerts)).max(least);
                let (cap, height, scrolls) = in_popup(&alerts);
                assert_close(cap, expected);
                assert!(whole_height(&alerts) > cap + 0.5);
                assert_close(height, cap);
                assert!(scrolls, "the page with alert cards does not scroll");

                assert_eq!(LONG_PLACE.chars().count(), 62);
                let mut long = denver.clone();
                long.header.place = LONG_PLACE.to_owned();
                let (cap, height, scrolls) = in_popup(&long);
                assert_close(cap, in_popup(&denver).0);
                let whole = whole_height(&long);
                assert!(
                    whole > whole_height(&denver) + 0.5,
                    "the name does not wrap"
                );
                assert_eq!(scrolls, whole > cap + 0.5, "{whole} px under {cap} px");
                assert!(height <= cap + 0.5, "{height} over {cap}");
            },
        );
    }
}

// In each family of the tests, the glyphs of every text of the forecast
// page stay inside the box of their own lines and no two texts cover the
// same pixels: on the pages of Denver, of Denver later with the warning
// line under the place, and of London, each with its menu; on the Denver
// page with Friday pressed and its text under the days, with an hour
// selected and its text under the hours, with five alert cards, and with
// a place name of 62 characters wrapped on its place line.
#[test]
fn no_text_of_a_forecast_page_is_drawn_over_another_in_either_family() {
    crate::i18n::testing::english();
    use crate::applet::tests::assert_no_text_over_another;

    for family in &FAMILIES {
        in_family(
            family,
            "applet::hours_tests::no_text_of_a_forecast_page_is_drawn_over_another_in_either_family",
            || {
                let denver = page_of_case("denver-fahrenheit");
                let friday = denver
                    .daily
                    .iter()
                    .find(|day| day.day == "Fri")
                    .expect("the Denver forecast has a Friday")
                    .date;
                let pressed = page_of_case_with(
                    "denver-fahrenheit",
                    popup::Expansions {
                        pressed: Some(friday),
                        ..popup::Expansions::default()
                    },
                );
                assert!(pressed.daily_text.is_some(), "Friday has no text");
                let selected = page_of_case_with(
                    "denver-fahrenheit",
                    popup::Expansions {
                        hour: Some(denver.hourly[1].start),
                        ..popup::Expansions::default()
                    },
                );
                assert!(selected.hour_text.is_some(), "the hour has no text");
                let model = crate::provider::sample_model();
                let alerts = page_with_alerts(Some(&model));
                assert!(!alerts.alerts.cards.is_empty());
                let mut long = denver.clone();
                long.header.place = LONG_PLACE.to_owned();
                let pages = [
                    ("denver", denver.clone()),
                    ("later", page_of_case("denver-later-fahrenheit")),
                    ("london", page_of_case("london-fahrenheit")),
                    ("Friday", pressed),
                    ("hour", selected),
                    ("alerts", alerts),
                    ("long name", long),
                ];
                for (name, shown) in pages {
                    let shown = with_menu(&shown);
                    let width = forecast::popup_width(&shown) - 2.0 * POPUP_PADDING;
                    // The process of the family prints its output when
                    // the check fails, so this names the page that failed.
                    println!("the page {name}");
                    assert_no_text_over_another(forecast::tests::forecast_page(shown), width);
                }
            },
        );
    }
}

// The recorded Denver page drawn whole is taller in the second family
// than in the test font, since its lines at 14 and 15 px are taller there:
// in each family every text of the page at those sizes is as tall as a
// whole number of lines, each the larger of 21 px and the own line of the
// faces that draw it alone. Each height is measured in a process of its
// own family, and the two are compared here.
#[test]
fn the_denver_page_is_taller_in_the_family_with_taller_lines() {
    crate::i18n::testing::english();
    use super::font_tests::{drawn, own_line};

    const TEST: &str =
        "applet::hours_tests::the_denver_page_is_taller_in_the_family_with_taller_lines";
    let height = || {
        // The page without its menu, whose labels stand on a line of their
        // own.
        let mut shown = page_of_case("denver-fahrenheit");
        shown.menu = false;
        let width = forecast::popup_width(&shown) - 2.0 * POPUP_PADDING;
        let page = forecast::tests::forecast_page(shown.clone());
        let mut checked = 0;
        for text in texts_in(page, width) {
            let size = text.size as u16;
            if !(14..=15).contains(&size) || text.content.is_empty() || text.needs.height == 0.0 {
                continue;
            }
            let alone = widget::text(text.content.clone())
                .size(size)
                .font(text.font);
            let line = own_line(&drawn(alone.into()).1, size).max(21.0);
            let lines = (text.needs.height / line).round();
            assert!(lines >= 1.0, "{:?} under {line} px", text.content);
            assert_close(text.needs.height, lines * line);
            checked += 1;
        }
        assert!(checked > 10, "{checked} texts at 14 and 15 px");
        whole_height(&shown)
    };
    let test_font = measured_in(&FAMILIES[0], TEST, height);
    let taller = measured_in(&FAMILIES[1], TEST, height);
    if let (Some(test_font), Some(taller)) = (test_font, taller) {
        assert!(
            taller > test_font + 0.5,
            "{taller} px against {test_font} px"
        );
    }
}

/// Gives the keyboard focus to the first widget that can take it, as Tab
/// does from nothing focused, and takes it from every other.
struct FocusFirst(bool);

impl cosmic::iced::core::widget::Operation for FocusFirst {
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
        if self.0 {
            state.unfocus();
        } else {
            state.focus();
            self.0 = true;
        }
    }
}

/// The messages that the key `key` pressed once sends from `page`.
fn key_on(page: &mut TestPage<'_>, key: cosmic::iced::keyboard::Key) -> Vec<Message> {
    let cursor = cosmic::iced::mouse::Cursor::Unavailable;
    page.update(&[key_event(key)], cursor).messages
}

/// The ID and the box of each widget of `page` that takes the focus and
/// has an ID, in the order of the focus.
fn focusables(page: &mut TestPage<'_>) -> Vec<(cosmic::iced::core::widget::Id, Rectangle)> {
    let found = page.walk().focusables.into_iter();
    found
        .filter_map(|widget| Some((widget.id?, widget.bounds)))
        .collect()
}

// The hours card of the Denver page is laid out as the popup builds it,
// each column's button inside the tooltip of its hour, and the card's
// tree is read as the screen reader gets it. Each hour of the strip gives
// exactly one button node, in the strip's order, named with the hour's
// name in the view state. Each node is the column's button itself, with
// the id that the button gives when the focus walks the card, so that a
// screen reader that acts on the node acts on the button. No node carries
// the words of a tooltip.
#[test]
fn each_column_of_the_strip_hands_the_screen_reader_its_hours_name() {
    use iced_accessibility::A11yId;
    use iced_accessibility::accesskit::Role;
    let shown = denver_page();
    assert!(!shown.hours_back);
    assert!(shown.hourly.len() > 1);
    let mut card = TestPage::new(hours_card(&shown), card_room());
    let tree = card.ui.a11y_nodes(cosmic::iced::mouse::Cursor::Unavailable);
    let nodes: Vec<_> = tree.root().iter().chain(tree.children()).collect();
    let buttons: Vec<(A11yId, Option<String>)> = nodes
        .iter()
        .filter(|node| node.node().role() == Role::Button)
        .map(|node| (node.id().clone(), node.node().label().map(str::to_owned)))
        .collect();
    let focusables = focusables(&mut card);
    assert_eq!(focusables.len(), shown.hourly.len());
    let expected: Vec<(A11yId, Option<String>)> = focusables
        .into_iter()
        .zip(&shown.hourly)
        .map(|((id, _), hour)| (A11yId::from(id), Some(hour.name.clone())))
        .collect();
    assert_eq!(buttons, expected);
    for node in &nodes {
        let label = node.node().label();
        assert!(
            shown.hourly.iter().all(|hour| label != Some(&hour.tooltip)),
            "{label:?}"
        );
    }
}

// A pointer that rests for the panel's 100 ms on a column of the strip in
// the Denver page brings up that hour's short forecast in a tooltip whose
// box ends 4 px above the column and spans the column's middle, and the
// pointer sends no message. The second to the fourth column are tried, in
// the strip's view; the first one's tooltip may be pushed in from the
// window's edge.
#[test]
fn a_rest_on_a_column_shows_its_hours_tooltip_above_it() {
    use super::forecast::HOUR_TOOLTIP_GAP;
    use super::forecast::tests::{forecast_page, tooltip_after_rest};
    use super::tests::{layout_in, leaves};
    crate::i18n::testing::english();
    let shown = denver_page();
    let page = || forecast_page(shown.clone());
    let parts = leaves(&layout_in(page(), CONTENT_WIDTH));
    let mut laid_out = TestPage::new(page(), Size::new(CONTENT_WIDTH, f32::INFINITY));
    let width = hour_column_width(&shown);
    let columns: Vec<_> = focusables(&mut laid_out)
        .into_iter()
        .map(|(_, bounds)| bounds)
        .filter(|bounds| bounds.width == width)
        .collect();
    assert_eq!(columns.len(), shown.hourly.len());
    for (column, hour) in columns.iter().zip(&shown.hourly).skip(1).take(3) {
        assert!(column.x + column.width < CONTENT_WIDTH, "{column:?}");
        let part = parts
            .iter()
            .position(|part| column.contains(part.center()))
            .expect("the column draws its time");
        let (tooltip, sent) = tooltip_after_rest(
            page,
            CONTENT_WIDTH,
            part,
            std::time::Duration::from_millis(120),
        );
        let tooltip = tooltip.expect("the tooltip shows after the rest");
        assert_eq!(tooltip.words, std::slice::from_ref(&hour.tooltip));
        let bottom = tooltip.bounds.y + tooltip.bounds.height;
        assert!(
            (bottom - (column.y - HOUR_TOOLTIP_GAP)).abs() < 0.5,
            "{tooltip:?} {column:?}"
        );
        let middle = column.center_x();
        assert!(
            tooltip.bounds.x <= middle && middle <= tooltip.bounds.x + tooltip.bounds.width,
            "{tooltip:?} {column:?}"
        );
        assert_eq!(sent, 0);
    }
}

// A keyboard user presses Space with no column focused, which sends
// nothing; then moves the focus to the first column of the strip, as Tab
// does, and presses Enter and then Space. Each of the two sends that
// column's hour, as a press of the pointer does.
#[test]
fn enter_and_space_on_the_focused_column_send_its_hour() {
    use cosmic::iced::keyboard::{Key, key::Named};
    let shown = denver_page();
    assert!(!shown.hours_back);
    let mut card = TestPage::new(hours_card(&shown), card_room());
    let space = Key::Character(" ".into());
    assert!(key_on(&mut card, space.clone()).is_empty());
    card.operate(&mut FocusFirst(false));
    let first = Message::HourPressed(shown.hourly[0].start);
    for key in [Key::Named(Named::Enter), space] {
        let sent = key_on(&mut card, key.clone());
        assert_eq!(
            sent.iter().map(|m| format!("{m:?}")).collect::<Vec<_>>(),
            [format!("{first:?}")],
            "{key:?}"
        );
    }
}

/// The event of `key` sent again by the repeat of a key held down.
pub(super) fn held_key_event(key: cosmic::iced::keyboard::Key) -> cosmic::iced::Event {
    use cosmic::iced::{Event, keyboard};
    let mut event = key_event(key);
    if let Event::Keyboard(keyboard::Event::KeyPressed { repeat, .. }) = &mut event {
        *repeat = true;
    }
    event
}

// A keyboard user moves the focus to the first column of the strip, as Tab
// does, and holds Enter down, then Space. The first press of each sends
// that column's hour once; the presses that the held key repeats send
// nothing, so the hour's text does not open and close at the repeat rate.
#[test]
fn a_held_enter_or_space_on_the_focused_column_sends_its_hour_once() {
    use cosmic::iced::keyboard::{Key, key::Named};
    let shown = denver_page();
    let mut card = TestPage::new(hours_card(&shown), card_room());
    card.operate(&mut FocusFirst(false));
    let first = format!("{:?}", Message::HourPressed(shown.hourly[0].start));
    for key in [Key::Named(Named::Enter), Key::Character(" ".into())] {
        let sent = key_on(&mut card, key.clone());
        let sent: Vec<_> = sent.iter().map(|m| format!("{m:?}")).collect();
        assert_eq!(sent, [first.as_str()], "{key:?}");
        let repeats = [held_key_event(key.clone()), held_key_event(key.clone())];
        let cursor = cosmic::iced::mouse::Cursor::Unavailable;
        let held = card.update(&repeats, cursor).messages;
        assert!(held.is_empty(), "{key:?}: {held:?}");
    }
}

/// The messages that a click from an assistive tool on the node of the
/// widget `id` sends from `page`, with the event as the toolkit builds it
/// from the tool's request.
fn assistive_click(page: &mut TestPage<'_>, id: &cosmic::iced::core::widget::Id) -> Vec<String> {
    use iced_accessibility::accesskit::{Action, ActionRequest, NodeId, TreeId};
    let node = u64::from(id.clone());
    let request = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: NodeId(node),
        data: None,
    };
    let event = cosmic::iced::Event::A11y(cosmic::iced::core::widget::Id::from(node), request);
    let cursor = cosmic::iced::mouse::Cursor::Unavailable;
    let sent = page.update(&[event], cursor).messages;
    sent.iter().map(|message| format!("{message:?}")).collect()
}

// The open popup of Denver shows the forecast page, and a screen reader
// clicks the node of the button named with the third hour's name, which
// is the third column of the strip, not the first button of the page.
// The click sends that hour's press and nothing else.
#[test]
fn an_assistive_click_on_the_third_hour_sends_that_hour() {
    use iced_accessibility::A11yId;
    use iced_accessibility::accesskit::Role;
    crate::i18n::testing::english();
    let applet = super::expansion_tests::open_applet();
    let shown = applet.shown_forecast();
    assert!(shown.hourly.len() > 3);
    let mut page = TestPage::new(applet.popup_content(Page::Forecast), card_room());
    let tree = page.ui.a11y_nodes(cosmic::iced::mouse::Cursor::Unavailable);
    let nodes: Vec<_> = tree.root().iter().chain(tree.children()).collect();
    let named = Some(shown.hourly[2].name.as_str());
    let third: Vec<_> = nodes
        .iter()
        .filter(|node| node.node().role() == Role::Button && node.node().label() == named)
        .collect();
    assert_eq!(third.len(), 1, "{named:?}");
    let A11yId::Widget(id) = third[0].id().clone() else {
        panic!("the node of the third hour is not a widget's");
    };
    let sent = assistive_click(&mut page, &id);
    let expected = format!("{:?}", Message::HourPressed(shown.hourly[2].start));
    assert_eq!(sent, [expected]);
}

// The open popup of Denver shows the forecast page, and a screen reader
// clicks the button of the menu that shows the settings, near the end of
// the page. The click sends only the move to the settings page; no other
// button of the page acts on it. A click on an id that no widget of the
// page has sends nothing.
#[test]
fn an_assistive_click_on_settings_sends_only_the_settings_page() {
    crate::i18n::testing::english();
    let applet = super::expansion_tests::open_applet();
    let mut page = TestPage::new(applet.popup_content(Page::Forecast), card_room());
    let walk = page.walk();
    let label = popup::menu_label(Page::Settings);
    let (_, text) = walk
        .texts
        .iter()
        .find(|(content, _)| *content == label)
        .expect("the menu shows the settings");
    let settings: Vec<_> = walk
        .focusables
        .iter()
        .filter(|widget| widget.bounds.contains(text.center()))
        .filter_map(|widget| widget.id.clone())
        .collect();
    assert_eq!(settings.len(), 1, "{label}");
    let sent = assistive_click(&mut page, &settings[0]);
    assert_eq!(sent, [format!("{:?}", Message::Show(Page::Settings))]);
    let nowhere = cosmic::iced::core::widget::Id::unique();
    assert_eq!(assistive_click(&mut page, &nowhere), Vec::<String>::new());
}
