//! The measure of a text in the popup, and the builders of a text on its
//! measured line. The height of a line and the width of a text are taken
//! from the faces that draw it in the user's font, so that every page of
//! the popup sizes its texts and boxes for that font and not only for the
//! default one. The pages take their texts from here.

use cosmic::iced::widget::text::LineHeight;
use cosmic::widget;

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
pub(super) fn widest<'a>(
    texts: impl IntoIterator<Item = (&'a str, u16, cosmic::font::Font)>,
) -> f32 {
    texts
        .into_iter()
        .map(|(text, size, font)| text_width(text, size, font))
        .fold(0.0, f32::max)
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
