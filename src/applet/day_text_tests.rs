//! Tests of the text part of the card of the days as it is drawn: the
//! forecast's words for the pressed day under the row, with a divider and
//! a point under the pressed column; nothing at all under the row for a day
//! with no text; no text in the hours card; and a press that opens the text
//! part leaves the row and the cards above it where they were on the
//! screen, as does a press on a day whose hours have no chance.

use super::expansion_tests::open_applet;
use super::forecast::{
    self, CARD_PADDING, DIVIDER, PERIOD_GAP, PERIOD_SIZE, POINT_SIDE, TEXT_PART_ABOVE,
    TEXT_PART_BELOW,
};
use super::test_page::{Drawn, DrawnText, TestPage, apply, card_room, page_room, texts_at, words};
use super::tests::{CONTENT_WIDTH, assert_no_text_over_another, layout_in, page_of};
use super::*;
use crate::applet::alerts::tests::texts_in;
use crate::popup::{DailyText, ForecastView, HourView, TextPeriod};
use cosmic::iced::core::{Point, mouse};
use cosmic::iced::font::Weight;
use cosmic::iced::runtime::user_interface::Cache;

/// What the card of the days of `page` draws in `theme`.
fn drawn_card(page: &ForecastView, theme: &cosmic::Theme) -> Drawn {
    TestPage::new(forecast::days_card(page), card_room()).draw(theme)
}

/// The paint part of the debug form of a drawn path.
fn paint_of(path: &str) -> &str {
    let start = path.find("paint:").expect("a drawn path has a paint");
    let end = path[start..]
        .find(", rule")
        .or_else(|| path[start..].find(", stroke"))
        .expect("a paint is followed by the rule or the stroke");
    &path[start..start + end]
}

/// A canvas that fills a small square with one colour and strokes its edge
/// with another, to learn how the renderer writes the paint of each.
struct Swatch(Color, Color);

impl cosmic::iced::widget::canvas::Program<Message, cosmic::Theme, cosmic::Renderer> for Swatch {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &cosmic::Renderer,
        _theme: &cosmic::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<cosmic::iced::widget::canvas::Geometry<cosmic::Renderer>> {
        use cosmic::iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let square = Path::rectangle(Point::ORIGIN, Size::new(4.0, 4.0));
        frame.fill(&square, self.0);
        frame.stroke(&square, Stroke::default().with_color(self.1));
        vec![frame.into_geometry()]
    }
}

/// The paints with which the renderer fills with `fill` and strokes with
/// `line`.
fn paints_of(fill: Color, line: Color, theme: &cosmic::Theme) -> (String, String) {
    let swatch = cosmic::iced::widget::canvas(Swatch(fill, line))
        .width(Length::Fixed(10.0))
        .height(Length::Fixed(10.0));
    let paths = TestPage::new(swatch.into(), Size::new(10.0, 10.0))
        .draw(theme)
        .paths;
    assert_eq!(paths.len(), 2, "{paths:?}");
    (
        paint_of(&paths[0].1).to_owned(),
        paint_of(&paths[1].1).to_owned(),
    )
}

/// The colour of the divider of a card in `theme`.
fn divider_colour(theme: &cosmic::Theme) -> Color {
    match forecast::card_divider_style(theme).background {
        Some(cosmic::iced::Background::Color(colour)) => colour,
        other => panic!("the divider has no plain colour: {other:?}"),
    }
}

/// Whether `colour` is the fill behind the pressed day's column in
/// `theme`.
fn is_marked(colour: Color, theme: &cosmic::Theme) -> bool {
    forecast::pressed_day_style(theme, true).background
        == Some(cosmic::iced::Background::Color(colour))
}

/// The Denver forecast with its popup open and the third day pressed, and
/// the page of that press.
fn third_day_pressed() -> (Sundog, ForecastView) {
    let mut applet = open_applet();
    let third = page_of(&applet).daily[2].date;
    apply(&mut applet, &[Message::DayPressed(third)]);
    let pressed = page_of(&applet);
    assert_eq!(pressed.pressed, Some(third));
    (applet, pressed)
}

/// The bottom edge of `bounds`.
fn bottom(bounds: &Rectangle) -> f32 {
    bounds.y + bounds.height
}

// The card of the days of Denver with the third day pressed, drawn with
// libcosmic's dark and light themes. Under the row, after 12 px, there is
// one divider of 1 px across the card's content in the divider colour.
// The point is a filled square turned by 45°, 10 px a side, with its
// centre on the middle of the divider's line and under the middle of the
// pressed column, filled with the card's colour and with a stroke in the
// accent colour along its two upper sides alone, above the divider. 12 px
// under the divider come the two periods, 8 px apart, each its name at
// 13 px in bold and then its text at 13 px in the normal weight, the day's
// text under the weekday and the night's under the forecast's name for it.
// No text of the card covers another.
#[test]
fn the_text_part_is_drawn_under_the_row_with_the_point_under_the_pressed_day() {
    let (_, pressed) = third_day_pressed();
    let text = pressed.daily_text.clone().expect("Denver has texts");
    assert_eq!(text.under, 2);
    assert_eq!(text.periods.len(), 2);

    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let Drawn { quads, paths, .. } = drawn_card(&pressed, &theme);
        let marked: Vec<Rectangle> = quads
            .iter()
            .filter(|(_, colour, _)| is_marked(*colour, &theme))
            .map(|(bounds, _, _)| *bounds)
            .collect();
        assert_eq!(marked.len(), 1, "{marked:?}");
        let column = marked[0];
        let dividers: Vec<Rectangle> = quads
            .iter()
            .filter(|(_, colour, _)| *colour == divider_colour(&theme))
            .map(|(bounds, _, _)| *bounds)
            .collect();
        assert_eq!(dividers.len(), 1, "{dividers:?}");
        let divider = dividers[0];
        assert_eq!(divider.y, bottom(&column) + TEXT_PART_ABOVE);
        assert_eq!(divider.height, DIVIDER);
        assert_eq!(divider.width, CONTENT_WIDTH - 2.0 * CARD_PADDING);

        assert_eq!(paths.len(), 2, "{paths:?}");
        let (fill, stroke) = (&paths[0], &paths[1]);
        assert!(fill.1.starts_with("Fill"), "{}", fill.1);
        assert!(stroke.1.starts_with("Stroke"), "{}", stroke.1);
        let diagonal = POINT_SIDE * std::f32::consts::SQRT_2;
        let middle = divider.y + DIVIDER / 2.0;
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        let (centre, square, upper) = (column.center_x(), fill.0, stroke.0);
        assert!(near(square.width, diagonal), "{square:?}");
        assert!(near(square.height, diagonal), "{square:?}");
        assert!(near(square.center_x(), centre), "{square:?} {column:?}");
        assert!(near(square.center_y(), middle), "{square:?} {divider:?}");
        assert!(near(upper.width, diagonal), "{upper:?}");
        assert!(near(upper.height, diagonal / 2.0), "{upper:?}");
        assert!(near(upper.center_x(), centre), "{upper:?}");
        assert!(near(bottom(&upper), middle), "{upper:?}");
        let card = forecast::point_fill(&theme);
        assert_eq!(
            Some(cosmic::iced::Background::Color(card)),
            forecast::card_style(&theme, false).background
        );
        let (fill_paint, line_paint) = paints_of(card, forecast::accent(&theme), &theme);
        assert_eq!(paint_of(&fill.1), fill_paint);
        assert_eq!(paint_of(&stroke.1), line_paint);

        let texts = texts_at(forecast::days_card(&pressed), card_room());
        let at = |wanted: &str| {
            texts
                .iter()
                .find(|(drawn, _)| drawn == wanted)
                .unwrap_or_else(|| panic!("{wanted:?} is not drawn: {:?}", words(&texts)))
                .1
        };
        let [day, night] = [&text.periods[0], &text.periods[1]];
        assert_eq!(at(&day.name).y, bottom(&divider) + TEXT_PART_BELOW);
        assert_eq!(at(&day.text).y, bottom(&at(&day.name)));
        assert_eq!(at(&night.name).y, bottom(&at(&day.text)) + PERIOD_GAP);
        assert_eq!(at(&night.text).y, bottom(&at(&night.name)));
        let all = words(&texts);
        let tail = &all[all.len() - 4..];
        assert_eq!(tail, [&day.name, &day.text, &night.name, &night.text]);
    }

    let drawn = texts_in(forecast::days_card(&pressed), CONTENT_WIDTH);
    let size = f32::from(PERIOD_SIZE);
    for period in &text.periods {
        let name = drawn.iter().find(|d| d.content == period.name).unwrap();
        assert_eq!((name.size, name.font.weight), (size, Weight::Bold));
        let words = drawn.iter().find(|d| d.content == period.text).unwrap();
        assert_eq!((words.size, words.font.weight), (size, Weight::Normal));
    }
    assert_no_text_over_another(forecast::days_card(&pressed), CONTENT_WIDTH);
}

// For each column of the row pressed in turn, the point stands under the
// middle of that column and of no other, at the popup's width and at a
// narrower one, so that it follows the columns as they are laid out.
#[test]
fn the_point_follows_the_pressed_column() {
    let (_, pressed) = third_day_pressed();
    let theme = cosmic::Theme::dark();
    for width in [CONTENT_WIDTH, CONTENT_WIDTH - 60.0] {
        for under in 0..pressed.daily.len() {
            let mut page = pressed.clone();
            for (index, day) in page.daily.iter_mut().enumerate() {
                day.marked = index == under;
            }
            page.daily_text = Some(DailyText {
                under,
                ..pressed.daily_text.clone().unwrap()
            });
            let room = Size::new(width, 100_000.0);
            let mut card = TestPage::new(forecast::days_card(&page), room);
            let Drawn { quads, paths, .. } = card.draw(&theme);
            let column = quads
                .iter()
                .find(|(_, colour, _)| is_marked(*colour, &theme))
                .expect("the pressed column is marked")
                .0;
            for (bounds, _) in &paths {
                assert!(
                    (bounds.center_x() - column.center_x()).abs() < 0.01,
                    "{width} {under}: {bounds:?} {column:?}"
                );
            }
        }
    }
}

// A pressed day with no text part, as every day of London and the Friday
// of the Denver forecast with its texts changed, draws nothing under the
// row: the card has the same texts as with no day pressed, no `No text
// forecast`, no divider and no point, and is no taller. A text part with
// a night alone draws the night's name first, with no empty day before it.
#[test]
fn a_day_without_text_draws_nothing_under_the_row() {
    let (_, pressed) = third_day_pressed();
    let mut silent = pressed.clone();
    silent.daily_text = None;
    let mut unpressed = silent.clone();
    unpressed.pressed = None;
    for day in &mut unpressed.daily {
        day.marked = false;
    }
    let theme = cosmic::Theme::light();
    let line = divider_colour(&theme);
    let Drawn { quads, paths, .. } = drawn_card(&silent, &theme);
    assert!(
        quads.iter().all(|(_, colour, _)| *colour != line),
        "{quads:?}"
    );
    assert_eq!(paths.len(), 0, "{paths:?}");
    let texts = texts_at(forecast::days_card(&silent), card_room());
    let before = texts_at(forecast::days_card(&unpressed), card_room());
    assert_eq!(words(&texts), words(&before));
    assert!(!words(&texts).contains(&"No text forecast"));
    let height = |page: &ForecastView| {
        layout_in(forecast::days_card(page), CONTENT_WIDTH)
            .bounds()
            .height
    };
    assert_eq!(height(&silent), height(&unpressed));

    let mut night_alone = pressed.clone();
    night_alone.daily_text = Some(DailyText {
        under: 2,
        periods: vec![TextPeriod {
            name: "Thursday Night".to_owned(),
            text: "Partly cloudy, with a low around 34.".to_owned(),
        }],
    });
    let texts = texts_at(forecast::days_card(&night_alone), card_room());
    let all = words(&texts);
    assert_eq!(
        &all[before.len()..],
        ["Thursday Night", "Partly cloudy, with a low around 34."]
    );
    let quads = drawn_card(&night_alone, &theme).quads;
    let divider = quads
        .iter()
        .find(|(_, colour, _)| *colour == divider_colour(&theme))
        .expect("the text part has its divider")
        .0;
    assert_eq!(texts[before.len()].1.y, bottom(&divider) + TEXT_PART_BELOW);
}

// The text part is in the card of the days alone: with a day pressed, the
// hours card draws neither the names nor the texts of its periods, and
// every text of the periods lies under every day's name and chance in the
// card of the days.
#[test]
fn the_text_part_is_in_the_card_of_the_days_and_not_in_the_hours() {
    let (_, pressed) = third_day_pressed();
    let text = pressed.daily_text.clone().unwrap();
    let hours = texts_at(forecast::hours_card(&pressed), card_room());
    let in_hours = words(&hours);
    for period in &text.periods {
        assert!(!in_hours.contains(&period.name.as_str()), "{}", period.name);
        assert!(!in_hours.contains(&period.text.as_str()), "{}", period.text);
    }
    let days = texts_at(forecast::days_card(&pressed), card_room());
    let row_bottom = pressed
        .daily
        .iter()
        .map(|day| {
            days.iter()
                .find(|(drawn, _)| *drawn == day.day)
                .map(|(_, bounds)| bottom(bounds))
                .unwrap()
        })
        .fold(0.0_f32, f32::max);
    for period in &text.periods {
        for wanted in [&period.name, &period.text] {
            let (_, bounds) = days.iter().find(|(drawn, _)| drawn == wanted).unwrap();
            assert!(bounds.y > row_bottom, "{wanted}: {bounds:?}");
        }
    }
}

/// The y of the last place where `wanted` is drawn among `texts`. The
/// weekday of a column of the row is also the mark of the first hour of
/// that day in the strip of the hours, which comes before the row.
fn y_of(texts: &[(String, Rectangle)], wanted: &str) -> f32 {
    texts
        .iter()
        .rev()
        .find(|(drawn, _)| drawn == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} is not drawn"))
        .1
        .y
}

// For each day of the Denver row pressed in turn, the whole forecast page
// with the day's text part and the same page without it are laid out
// alike down to the row: every text of the page without the text part,
// the header, the conditions, the hours and the row of the days, is at
// the same place on the page with it, and the periods come after all of
// them, under the row. The text part adds height under the row alone.
#[test]
fn the_text_part_opens_under_the_row_and_moves_nothing_above_it() {
    let mut applet = open_applet();
    let dates: Vec<_> = page_of(&applet).daily.iter().map(|d| d.date).collect();
    for date in dates {
        apply(&mut applet, &[Message::DayPressed(date)]);
        let with = page_of(&applet);
        assert_eq!(with.pressed, Some(date));
        let text = with.daily_text.clone().expect("each Denver day has text");
        let mut without = with.clone();
        without.daily_text = None;
        let shown = texts_at(forecast::tests::forecast_page(with.clone()), page_room());
        let plain = texts_at(forecast::tests::forecast_page(without), page_room());
        let names: Vec<&str> = text
            .periods
            .iter()
            .flat_map(|p| [p.name.as_str(), p.text.as_str()])
            .collect();
        let kept: Vec<&(String, Rectangle)> = shown
            .iter()
            .filter(|(drawn, _)| !names.contains(&drawn.as_str()))
            .collect();
        assert_eq!(kept.len(), plain.len(), "{date}");
        for ((drawn, bounds), (alone, place)) in kept.iter().map(|t| (&t.0, &t.1)).zip(&plain) {
            assert_eq!((drawn, bounds.y), (alone, place.y), "{date}");
        }
        let row = with
            .daily
            .iter()
            .map(|day| y_of(&shown, &day.day))
            .fold(0.0_f32, f32::max);
        for period in &text.periods {
            assert!(y_of(&shown, &period.name) > row, "{date} {}", period.name);
        }
        apply(&mut applet, &[Message::DayPressed(date)]);
    }
}

// The whole forecast page of Denver in a popup half as tall as its
// largest, its body scrolled part of the way down. A press on the fourth
// day, whose hours have a chance of precipitation as the next 24 hours
// have, opens its text part: the body keeps its offset, and the place
// line, the temperature, the title of the hours card, the heading of the
// days and the name of every day stay at the same place on the screen,
// while the periods of the text part are drawn under the row.
#[test]
fn a_press_opens_the_text_part_with_the_row_and_the_cards_above_in_place() {
    crate::i18n::testing::english();
    let mut applet = open_applet();
    let shown = page_of(&applet);
    let drawn = forecast::tests::forecast_page(shown.clone());
    let mut page = TestPage::new(drawn, page_room());
    page.turn_wheel(Point::new(CONTENT_WIDTH / 2.0, 120.0), -40.0);
    let before = page.walk();
    // The body holds every other area that scrolls, so the walk gives it
    // last.
    let body = before.scrollables.last().unwrap().offset;
    assert!(body.y > 0.0, "the body did not scroll: {body:?}");

    let fourth = shown.daily[3].date;
    apply(&mut applet, &[Message::DayPressed(fourth)]);
    let pressed = page_of(&applet);
    let rainy = pressed
        .hourly
        .iter()
        .any(|hour| hour.precipitation.is_some());
    assert!(rainy, "the fourth day's hours have no chance");
    let drawn = forecast::tests::forecast_page(pressed.clone());
    let after = TestPage::on_cache(drawn, page_room(), page.into_cache()).walk();
    let body_after = after.scrollables.last().unwrap().offset;
    assert_eq!(body_after, body, "the body moved");

    let current = shown.current.as_ref().unwrap();
    let mut kept: Vec<String> = vec![
        shown.header.place.clone(),
        current.temperature.clone(),
        popup::DAYS_TITLE.to_uppercase(),
    ];
    kept.extend(shown.daily.iter().map(|day| day.day.clone()));
    for wanted in &kept {
        assert_eq!(
            y_of(&before.texts, wanted),
            y_of(&after.texts, wanted),
            "{wanted}"
        );
    }
    assert_eq!(
        y_of(&before.texts, &shown.hours_title.to_uppercase()),
        y_of(&after.texts, &pressed.hours_title.to_uppercase())
    );
    let text = pressed.daily_text.unwrap();
    let row = shown
        .daily
        .iter()
        .map(|day| y_of(&after.texts, &day.day))
        .fold(0.0_f32, f32::max);
    for period in &text.periods {
        assert!(y_of(&after.texts, &period.name) > row, "{}", period.name);
        assert!(!before.texts.iter().any(|(drawn, _)| *drawn == period.text));
    }
}

// The Denver forecast, whose next 24 hours have a chance of precipitation,
// with Thursday pressed, a day none of whose hours has one. Each column of
// Thursday is as tall as a column with a chance, because it keeps an empty
// line in place of the chance, so the hours card keeps the height it had
// with no day pressed, and the heading of the days and the name of every
// day in the row stay where they were on the page.
#[test]
fn a_day_with_no_chance_in_its_hours_keeps_the_hours_card_and_the_row_in_place() {
    crate::i18n::testing::english();
    let mut applet = open_applet();
    let shown = page_of(&applet);
    let rainy = shown
        .hourly
        .iter()
        .find(|hour| hour.precipitation.is_some())
        .expect("the next 24 hours have a chance")
        .clone();
    let thursday = shown
        .daily
        .iter()
        .find(|day| day.date.weekday_from_monday() == 3)
        .expect("Thursday is in the row")
        .date;
    apply(&mut applet, &[Message::DayPressed(thursday)]);
    let pressed = page_of(&applet);
    assert_eq!(pressed.pressed, Some(thursday));
    assert!(!pressed.hourly.is_empty());
    assert!(
        pressed
            .hourly
            .iter()
            .all(|hour| hour.precipitation.is_none()),
        "an hour of Thursday has a chance"
    );

    let column = |hour: &HourView| {
        layout_in(hours::hour_column(hour), forecast::HOUR_COLUMN)
            .bounds()
            .height
    };
    for hour in &pressed.hourly {
        assert_eq!(column(hour), column(&rainy), "{}", hour.time);
    }
    let card = |page: &ForecastView| {
        layout_in(forecast::hours_card(page), CONTENT_WIDTH)
            .bounds()
            .height
    };
    assert_eq!(card(&pressed), card(&shown));

    let before = texts_at(forecast::tests::forecast_page(shown.clone()), page_room());
    let after = texts_at(forecast::tests::forecast_page(pressed), page_room());
    let mut kept = vec![popup::DAYS_TITLE.to_uppercase()];
    kept.extend(shown.daily.iter().map(|day| day.day.clone()));
    for wanted in &kept {
        assert_eq!(y_of(&before, wanted), y_of(&after, wanted), "{wanted}");
    }
}

/// Lays out `element` in `room` in the theme's font, draws it, and gives
/// the box of the text part of the pressed day and each text drawn.
#[track_caller]
fn part_and_texts(element: Element<'_, Message>, room: Size) -> (Rectangle, Vec<DrawnText>) {
    let renderer = super::font_tests::measuring_renderer();
    let mut page = TestPage::with_renderer(element, room, Cache::default(), renderer);
    let part = page.walk().container(&body_scroll::TEXT_PART);
    let texts = page.draw(&cosmic::Theme::dark()).texts;
    (part.expect("the text part is laid out"), texts)
}

// The Denver forecast with each day of the row pressed in turn, in each
// font family of the tests, at the popup's width in that family. The text
// part is as tall as the room above and under its divider and, for each
// period, the lines of its name and of its text, each line the larger of
// 21 px and the own line of the faces that draw that text, with the gap
// between the periods. Every number comes from the layout of the family,
// so that a part sized by the lines of one font fails in the other, where
// the texts wrap onto other lines. No text of the card covers another.
#[test]
fn the_text_part_is_as_tall_as_its_measured_lines_in_each_family() {
    for family in &super::font_tests::FAMILIES {
        super::font_tests::in_family(
            family,
            "applet::day_text_tests::the_text_part_is_as_tall_as_its_measured_lines_in_each_family",
            text_part_holds_its_measured_lines,
        );
    }
}

fn text_part_holds_its_measured_lines() {
    let mut applet = open_applet();
    let dates: Vec<_> = page_of(&applet).daily.iter().map(|day| day.date).collect();
    let width = forecast::popup_width(&page_of(&applet)) - 2.0 * POPUP_PADDING;
    let room = Size::new(width, 100_000.0);
    let mut wrapped = false;
    for date in dates {
        apply(&mut applet, &[Message::DayPressed(date)]);
        let pressed = page_of(&applet);
        let text = pressed
            .daily_text
            .clone()
            .expect("each Denver day has a text");
        let (part, texts) = part_and_texts(forecast::days_card(&pressed), room);
        let laid = |words: &str| {
            texts
                .iter()
                .find(|laid| laid.words == words)
                .unwrap_or_else(|| panic!("{words:?} is not drawn"))
        };
        let lines_of = |words: &str| {
            let laid = laid(words);
            let line =
                super::font_tests::own_line(&laid.faces, PERIOD_SIZE).max(measure::BODY_LINE);
            laid.lines as f32 * line
        };
        let mut tall = TEXT_PART_ABOVE + DIVIDER + TEXT_PART_BELOW;
        for period in &text.periods {
            tall += lines_of(&period.name) + lines_of(&period.text);
        }
        tall += PERIOD_GAP * (text.periods.len() - 1) as f32;
        wrapped |= text
            .periods
            .iter()
            .any(|period| laid(&period.text).lines > 1);
        assert!(
            (part.height - tall).abs() <= 0.5,
            "{date}: the text part is {} px, its lines {tall} px",
            part.height
        );
        assert_no_text_over_another(forecast::days_card(&pressed), width);
    }
    assert!(wrapped, "no text of a day wraps");
}
