//! sundog's own weather icons, and which of them a condition shows.
//!
//! The icons are colour SVG files of 64 by 64 in `data/icons/weather/`,
//! built into the binary so that no icon is read from the disk at run time
//! and the panel looks the same whatever icon theme the desktop uses. A
//! thin outline keeps a white cloud visible on a light panel, so one file
//! serves both the light and the dark theme.
//!
//! An hourly or a daily entry shows its condition by day or by night. The
//! current conditions also show where the sun stands: at sunrise and at
//! sunset the sun sits on the horizon, and at night the moon shows in its
//! phase while it is above the horizon, or a star in its place while it is
//! not. Conditions whose cloud, storm, dust or smoke hides the sky have one
//! file for all times.

use crate::provider::Condition;
use crate::provider::alerts::Level;
use crate::sky::{Phase, TimeOfDay};

/// The file shown when there is nothing to show: before the first forecast,
/// with no place, and for a forecast that has no current conditions.
pub const UNKNOWN: &str = "unknown.svg";

/// One icon file: its name, and its bytes built into the binary.
macro_rules! icon_file {
    ($stem:literal, $suffix:literal) => {
        (
            concat!($stem, $suffix),
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/data/icons/weather/",
                $stem,
                $suffix
            )) as &[u8],
        )
    };
}

/// Every icon file, by the kind of sky of each condition's icon: `open`
/// icons have every version (day, sunrise, sunset, the plain night of the
/// entries, a night in each phase of the moon and a night with the moon
/// down), `veiled` icons all but the sunrise and the sunset, and `one` icons
/// a single file.
macro_rules! weather_files {
    (
        open: [$($open:literal),* $(,)?],
        veiled: [$($veiled:literal),* $(,)?],
        one: [$($one:literal),* $(,)?] $(,)?
    ) => {
        const WEATHER: &[(&str, &[u8])] = &[
            $(
                icon_file!($open, "-day.svg"),
                icon_file!($open, "-sunrise.svg"),
                icon_file!($open, "-sunset.svg"),
                icon_file!($open, "-night.svg"),
                icon_file!($open, "-night-new.svg"),
                icon_file!($open, "-night-waxing-crescent.svg"),
                icon_file!($open, "-night-first-quarter.svg"),
                icon_file!($open, "-night-waxing-gibbous.svg"),
                icon_file!($open, "-night-full.svg"),
                icon_file!($open, "-night-waning-gibbous.svg"),
                icon_file!($open, "-night-last-quarter.svg"),
                icon_file!($open, "-night-waning-crescent.svg"),
                icon_file!($open, "-night-moondown.svg"),
            )*
            $(
                icon_file!($veiled, "-day.svg"),
                icon_file!($veiled, "-night.svg"),
                icon_file!($veiled, "-night-new.svg"),
                icon_file!($veiled, "-night-waxing-crescent.svg"),
                icon_file!($veiled, "-night-first-quarter.svg"),
                icon_file!($veiled, "-night-waxing-gibbous.svg"),
                icon_file!($veiled, "-night-full.svg"),
                icon_file!($veiled, "-night-waning-gibbous.svg"),
                icon_file!($veiled, "-night-last-quarter.svg"),
                icon_file!($veiled, "-night-waning-crescent.svg"),
                icon_file!($veiled, "-night-moondown.svg"),
            )*
            $(icon_file!($one, ".svg"),)*
        ];
    };
}

weather_files! {
    open: [
        "clear",
        "mostly_clear",
        "partly_cloudy",
        "windy_clear",
        "windy_mostly_clear",
        "windy_partly_cloudy",
        "hot",
        "cold",
    ],
    veiled: [
        "mostly_cloudy",
        "windy_mostly_cloudy",
        "showers",
        "showers_mostly_clear",
        "snow_showers",
        "thunderstorm_partly_cloudy",
        "thunderstorm_mostly_clear",
        "haze",
    ],
    one: [
        "cloudy",
        "windy_cloudy",
        "fog",
        "smoke",
        "dust",
        "drizzle",
        "rain",
        "freezing_rain",
        "rain_freezing_rain",
        "snow",
        "rain_snow",
        "blizzard",
        "ice_pellets",
        "rain_sleet",
        "snow_sleet",
        "snow_freezing_rain",
        "graupel",
        "snow_grains",
        "thunderstorm",
        "hail",
        "tornado",
        "hurricane",
        "tropical_storm",
        "severe",
        "unknown",
    ],
}

/// The bytes of the icon file `name`, or none for a name that is not one
/// of sundog's icons.
pub fn bytes(name: &str) -> Option<&'static [u8]> {
    WEATHER
        .iter()
        .find(|(file, _)| *file == name)
        .map(|(_, bytes)| *bytes)
}

/// The small glyphs of the popup: one-colour SVG files of 24 by 24 in
/// `data/icons/glyphs/`, drawn with `currentColor` so that the view gives
/// them the colour of the text around them. They are built in for the same
/// reason as the weather icons: a theme's named icons differ from one icon
/// theme to the next.
pub mod glyphs {
    macro_rules! glyph {
        ($name:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/data/icons/glyphs/",
                $name,
                "-symbolic.svg"
            ))
        };
    }

    /// The warning triangle at the start of an alert card's top line.
    pub const WARNING: &[u8] = glyph!("warning");
    /// The chevron after a text that opens something below it.
    pub const CHEVRON_DOWN: &[u8] = glyph!("chevron-down");
    /// The chevron after a text that closes what is open above it.
    pub const CHEVRON_UP: &[u8] = glyph!("chevron-up");
    /// The arrow of the button that goes back to the forecast page.
    pub const GO_PREVIOUS: &[u8] = glyph!("go-previous");
    /// The menu entry that shows the settings page.
    pub const GEAR: &[u8] = glyph!("gear");
    /// The menu entry that shows the About page.
    pub const INFO: &[u8] = glyph!("info");
    /// The button that removes a place from the user's list.
    pub const DELETE: &[u8] = glyph!("delete");
    /// A result of the place search, which adds the place when pressed.
    pub const LIST_ADD: &[u8] = glyph!("list-add");
    /// The start of the place search field.
    pub const SEARCH: &[u8] = glyph!("search");
    /// The end of a link that opens in the browser.
    pub const EXTERNAL_LINK: &[u8] = glyph!("external-link");
    /// The button that copies text to the clipboard.
    pub const COPY: &[u8] = glyph!("copy");

    /// Every glyph by the name that the view state gives it, which is the
    /// file name without `-symbolic.svg`. The glyphs that a page draws by
    /// their own constant are here as well, so that every file of the
    /// folder is built in and checked against its source.
    pub const ALL: [(&str, &[u8]); 18] = [
        ("thermometer", glyph!("thermometer")),
        ("wind", glyph!("wind")),
        ("drop", glyph!("drop")),
        ("umbrella", glyph!("umbrella")),
        ("snowflake", glyph!("snowflake")),
        ("clock", glyph!("clock")),
        ("chevron-down", CHEVRON_DOWN),
        ("chevron-up", CHEVRON_UP),
        ("go-previous", GO_PREVIOUS),
        ("gear", GEAR),
        ("info", INFO),
        ("delete", DELETE),
        ("list-add", LIST_ADD),
        ("search", SEARCH),
        ("external-link", EXTERNAL_LINK),
        ("copy", COPY),
        ("warning", WARNING),
        // The crossed-out bell beside the place name of a place that gets
        // alerts from no provider.
        ("bell-off", glyph!("bell-off")),
    ];

    /// The bytes of the glyph `name`, or none for a name that is not one
    /// of the glyphs.
    pub fn bytes(name: &str) -> Option<&'static [u8]> {
        ALL.iter()
            .find(|(glyph, _)| *glyph == name)
            .map(|(_, bytes)| *bytes)
    }
}

/// The "!" badge that marks an active weather alert on the panel's icon: a
/// disc in the bottom right corner of the 64 by 64 box, with a white stroke
/// and dot drawn as shapes, so that no font is needed. `FILL` is the colour
/// of the alert's level and `RING` the colour of the panel behind the icon.
const BADGE: &str = concat!(
    r##"<g><circle cx="49" cy="49" r="13" fill="FILL" stroke="RING" stroke-width="4"/>"##,
    r##"<path d="M49 42v8" fill="none" stroke="#FFFFFF" stroke-width="5" stroke-linecap="round"/>"##,
    r##"<circle cx="49" cy="56" r="2.6" fill="#FFFFFF"/></g>"##,
);

/// The colour of an alert's level, shared by the badge and the large "!"
/// so that a blink never shows two colours for one alert. The colours are
/// fixed rather than the theme's, so that a level reads the same on every
/// panel: red for the levels that call for action, amber for `moderate`,
/// grey below that.
#[derive(Clone, Copy)]
enum Tone {
    Red,
    Amber,
    Grey,
}

/// The fill of each tone, `#RRGGBB`, as a literal that the large "!"
/// can be built from at compile time.
macro_rules! tone_fill {
    (Red) => {
        "#E5484D"
    };
    (Amber) => {
        "#E9A90F"
    };
    (Grey) => {
        "#8A8A8A"
    };
}

impl Tone {
    fn of(level: Level) -> Tone {
        match level {
            Level::Extreme | Level::Severe => Tone::Red,
            Level::Moderate => Tone::Amber,
            Level::Minor | Level::Unknown => Tone::Grey,
        }
    }

    fn fill(self) -> &'static str {
        match self {
            Tone::Red => tone_fill!(Red),
            Tone::Amber => tone_fill!(Amber),
            Tone::Grey => tone_fill!(Grey),
        }
    }

    fn large_mark(self) -> &'static str {
        match self {
            Tone::Red => LARGE_RED,
            Tone::Amber => LARGE_AMBER,
            Tone::Grey => LARGE_GREY,
        }
    }
}

/// The colour of the badge's disc for an alert of `level`.
pub fn badge_fill(level: Level) -> &'static str {
    Tone::of(level).fill()
}

/// The bytes of the large "!" drawn in the colour `fill` with an edge of
/// the colour `edge`: a tapered bar and a dot that fill the 64 by 64 box,
/// drawn as shapes, so that the mark looks the same whatever fonts the
/// system has. The edge layer lies under the fill and shows 2 units round
/// it, so that one of the two colours stands out on a light panel and the
/// other on a dark one.
macro_rules! large_mark {
    ($fill:expr, $edge:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">"#,
            "\n",
            r#"<path d="M25 8H39L36 39H28Z" fill=""#,
            $edge,
            r#"" stroke=""#,
            $edge,
            r#"" stroke-width="10" stroke-linejoin="round"/>"#,
            "\n",
            r#"<circle cx="32" cy="54" r="8.5" fill=""#,
            $edge,
            r#""/>"#,
            "\n",
            r#"<path d="M25 8H39L36 39H28Z" fill=""#,
            $fill,
            r#"" stroke=""#,
            $fill,
            r#"" stroke-width="6" stroke-linejoin="round"/>"#,
            "\n",
            r#"<circle cx="32" cy="54" r="6.5" fill=""#,
            $fill,
            r#""/>"#,
            "\n",
            "</svg>\n",
        )
    };
}

/// The large "!" of each colour of the badge. They are fixed texts, made
/// from no icon file, so the mark is the same over every weather icon and
/// over the theme's warning icon that shows when no forecast could be had.
const LARGE_RED: &str = large_mark!(tone_fill!(Red), "#A3262B");
const LARGE_AMBER: &str = large_mark!(tone_fill!(Amber), "#8F6400");
const LARGE_GREY: &str = large_mark!(tone_fill!(Grey), "#4F4F4F");

/// The bytes of the large "!" for an alert of `level`, in the badge's
/// colour for that level, with an edge of a darker shade. While an alert
/// is new, the panel shows it in turn with the weather icon, because the
/// small badge alone proved too hard to see at a glance.
pub fn large_mark(level: Level) -> &'static [u8] {
    Tone::of(level).large_mark().as_bytes()
}

/// A colour of the theme, with channels from 0 to 1, as `#RRGGBB`: each
/// channel times 255, rounded with halves up and held to 0 to 255.
pub fn hex_colour(red: f32, green: f32, blue: f32) -> String {
    let channel = |c: f32| (f64::from(c) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        channel(red),
        channel(green),
        channel(blue)
    )
}

/// The bytes of an icon file with the badge drawn over it, in the colour
/// `fill` with a ring of the colour `ring`, so that the badge stands out of
/// the icon as if cut out of it. The badge goes in right before the last
/// `</svg>`, so that it is drawn last, over everything else; a file with
/// no `</svg>` is given back as it is.
pub fn badged(file: &[u8], fill: &str, ring: &str) -> Vec<u8> {
    let Some(end) = file.windows(6).rposition(|w| w == b"</svg>") else {
        return file.to_vec();
    };
    let badge = BADGE.replace("FILL", fill).replace("RING", ring);
    let mut out = Vec::with_capacity(file.len() + badge.len() + 1);
    out.extend_from_slice(&file[..end]);
    out.extend_from_slice(badge.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(&file[end..]);
    out
}

/// How much of the sky a condition's icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sky {
    /// The sun stands in an open sky, so it can sit on the horizon at
    /// sunrise and sunset, and the moon shows at night.
    Open,
    /// The sky shows past cloud, rain, lightning or haze, which fill the
    /// place of the horizon: a day and a night version, but no sun on the
    /// horizon.
    Veiled,
    /// The cloud, storm, dust or smoke hides the sky: one file at all
    /// times.
    Hidden,
}

fn sky(condition: Condition) -> Sky {
    use Condition::*;
    match condition {
        Clear | MostlyClear | PartlyCloudy | WindyClear | WindyMostlyClear | WindyPartlyCloudy
        | Hot | Cold => Sky::Open,
        MostlyCloudy
        | WindyMostlyCloudy
        | Showers
        | ShowersMostlyClear
        | ThunderstormPartlyCloudy
        | ThunderstormMostlyClear
        | SnowShowers
        | Haze => Sky::Veiled,
        Cloudy | WindyCloudy | Fog | Smoke | Dust | Drizzle | Rain | FreezingRain
        | RainFreezingRain | Snow | RainSnow | Blizzard | Sleet | RainSleet | SnowSleet
        | SnowFreezingRain | Graupel | SnowGrains | Thunderstorm | Hail | Tornado | Hurricane
        | TropicalStorm | Severe | Unknown => Sky::Hidden,
    }
}

/// The start of the file names of a condition: its name, except for sleet,
/// whose icon of ice beads is named for what sleet is in American use, ice
/// pellets.
fn stem(condition: Condition) -> &'static str {
    match condition {
        Condition::Sleet => "ice_pellets",
        other => other.name(),
    }
}

/// The built-in name equal to `name`. Every name that the functions below
/// make is one of the set; the file for nothing to show stands in for any
/// other, so that a gap shows as an unknown sky rather than as no icon.
fn built_in(name: &str) -> &'static str {
    WEATHER
        .iter()
        .find(|(file, _)| *file == name)
        .map_or(UNKNOWN, |(file, _)| *file)
}

/// The file of an hourly or a daily entry, by its condition and whether it
/// is of the day. A daily entry is of the day period, so it is always shown
/// by day. These night files show a plain crescent: an entry stands for an
/// hour or a period ahead, not for the sky of now, so its moon is not
/// worked out.
pub fn entry(condition: Condition, is_day: bool) -> &'static str {
    let stem = stem(condition);
    match (sky(condition), is_day) {
        (Sky::Hidden, _) => built_in(&format!("{stem}.svg")),
        (_, true) => built_in(&format!("{stem}-day.svg")),
        (_, false) => built_in(&format!("{stem}-night.svg")),
    }
}

/// Where the sun and the moon stand at the place now, as the icon of the
/// current conditions needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkyNow {
    pub time_of_day: TimeOfDay,
    /// Whether the sun is above the horizon, which matters within half an
    /// hour of a sunrise or a sunset.
    pub sun_up: bool,
    /// The phase of the moon as the place sees it, mirrored south of the
    /// equator.
    pub phase: Phase,
    /// Whether the moon is above the horizon.
    pub moon_up: bool,
}

/// What an icon file of the current conditions shows of the sky, so that
/// the tooltip can say in words what the picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Day,
    /// The sun on the horizon, rising.
    Sunrise,
    /// The sun on the horizon, setting.
    Sunset,
    /// A night with the moon in its phase.
    Moon,
    /// A night with the moon below the horizon: a star where the moon would
    /// be.
    MoonDown,
    /// One file for all times, whose weather hides the sky.
    One,
}

impl Shows {
    /// The name that the expected files use: the tables under
    /// `tests/data/expected/` that the tests compare the icons with.
    #[cfg(test)]
    pub fn name(self) -> &'static str {
        match self {
            Shows::Day => "day",
            Shows::Sunrise => "sunrise",
            Shows::Sunset => "sunset",
            Shows::Moon => "moon",
            Shows::MoonDown => "moondown",
            Shows::One => "one",
        }
    }
}

/// The file of the current conditions, and what it shows, by their
/// condition and where the sun and the moon stand at the place now. The
/// moon is drawn only at night and only while it is above the horizon,
/// so that the icon never shows a moon that nobody there could see. A
/// veiled sky has no sun on the horizon, so within half an hour of a
/// sunrise or a sunset it shows its day file while the sun is up and its
/// night file once the sun is down.
pub fn current(condition: Condition, now: SkyNow) -> (&'static str, Shows) {
    let stem = stem(condition);
    let night = || {
        if now.moon_up {
            (
                built_in(&format!("{stem}-night-{}.svg", now.phase.name())),
                Shows::Moon,
            )
        } else {
            (
                built_in(&format!("{stem}-night-moondown.svg")),
                Shows::MoonDown,
            )
        }
    };
    let day = || (built_in(&format!("{stem}-day.svg")), Shows::Day);
    match (sky(condition), now.time_of_day) {
        (Sky::Hidden, _) => (built_in(&format!("{stem}.svg")), Shows::One),
        (_, TimeOfDay::Day) => day(),
        (_, TimeOfDay::Night) => night(),
        (Sky::Open, TimeOfDay::Sunrise) => {
            (built_in(&format!("{stem}-sunrise.svg")), Shows::Sunrise)
        }
        (Sky::Open, TimeOfDay::Sunset) => (built_in(&format!("{stem}-sunset.svg")), Shows::Sunset),
        (Sky::Veiled, TimeOfDay::Sunrise | TimeOfDay::Sunset) if now.sun_up => day(),
        (Sky::Veiled, TimeOfDay::Sunrise | TimeOfDay::Sunset) => night(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::v02::read_tsv;
    use crate::testing::{names_in, overlay, overlay_names};
    use std::collections::BTreeSet;

    fn condition(name: &str) -> Condition {
        *Condition::ALL
            .iter()
            .find(|c| c.name() == name)
            .unwrap_or_else(|| panic!("{name}"))
    }

    fn time_of_day(name: &str) -> TimeOfDay {
        [
            TimeOfDay::Day,
            TimeOfDay::Sunrise,
            TimeOfDay::Sunset,
            TimeOfDay::Night,
        ]
        .into_iter()
        .find(|t| t.name() == name)
        .unwrap_or_else(|| panic!("{name}"))
    }

    fn phase(name: &str) -> Phase {
        *Phase::ALL
            .iter()
            .find(|p| p.name() == name)
            .unwrap_or_else(|| panic!("{name}"))
    }

    /// The files that the expected tables of the current conditions and of
    /// the entries name.
    fn named_in_tables() -> BTreeSet<String> {
        let current = read_tsv("expected/icons/current.tsv");
        let hourly = read_tsv("expected/icons/hourly.tsv");
        current
            .iter()
            .chain(hourly.iter())
            .map(|row| row["file"].clone())
            .collect()
    }

    // The folder of the product's icons holds exactly the files of the
    // expected icon set, byte for byte: 217 files, with a night with the
    // moon down for each icon that shows the sky, the snow showers in every
    // phase of the moon, and without the old sleet file of drop, flake and
    // pellet, which no condition takes. Each
    // of them is built into the binary with those same bytes, and nothing
    // else is. Every file that the expected tables name is one of them, and
    // each of them is named there, so no icon is missing and none is left
    // over.
    #[test]
    fn the_icons_built_in_are_the_expected_files_byte_for_byte() {
        let expected = overlay_names("icons/weather");
        assert_eq!(expected.len(), 217);
        assert!(!expected.iter().any(|name| name == "sleet.svg"));
        for name in [
            "clear-night-moondown.svg",
            "drizzle.svg",
            "snow_grains.svg",
            "hail.svg",
            "snow_showers-day.svg",
            "snow_showers-night.svg",
            "snow_showers-night-full.svg",
            "snow_showers-night-moondown.svg",
        ] {
            assert!(expected.iter().any(|file| file == name), "{name}");
        }
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/data/icons/weather");
        assert_eq!(names_in(folder), expected);

        let built: BTreeSet<&str> = WEATHER.iter().map(|(name, _)| *name).collect();
        assert_eq!(built.len(), WEATHER.len(), "a file is built in twice");
        assert_eq!(
            built,
            expected.iter().map(String::as_str).collect::<BTreeSet<_>>()
        );
        for name in &expected {
            let want = std::fs::read(overlay(&format!("icons/weather/{name}"))).unwrap();
            let on_disk = std::fs::read(format!("{folder}/{name}")).unwrap();
            assert!(
                on_disk == want,
                "{name} in data/ differs from the expected file"
            );
            assert!(
                bytes(name) == Some(want.as_slice()),
                "{name} built in differs from the expected file"
            );
        }

        let named = named_in_tables();
        assert_eq!(
            named,
            expected.iter().cloned().collect::<BTreeSet<_>>(),
            "the tables and the icon set name different files"
        );
    }

    // Each of the 41 conditions by day and by night gives the file of the
    // expected table of the entries, for the strip of hours and the row of
    // days: the sixteen icons that show the sky, snow showers among them,
    // have a day and a night file, sleet takes the ice beads, and the rest,
    // drizzle, snow grains and hail among them, have one file.
    #[test]
    fn each_entry_gives_the_file_of_its_condition_by_day_or_night() {
        let rows = read_tsv("expected/icons/hourly.tsv");
        assert_eq!(rows.len(), 82);
        assert_eq!(rows.len(), 2 * Condition::ALL.len());
        assert_eq!(entry(Condition::Sleet, true), "ice_pellets.svg");
        assert_eq!(entry(Condition::Showers, false), "showers-night.svg");
        assert_eq!(
            entry(Condition::SnowShowers, false),
            "snow_showers-night.svg"
        );
        assert_eq!(entry(Condition::Hail, false), "hail.svg");
        for row in rows {
            let is_day = row["is_day"] == "true";
            assert_eq!(
                entry(condition(&row["condition"]), is_day),
                row["file"],
                "{} {}",
                row["condition"],
                row["is_day"]
            );
        }
    }

    /// Where the sun and the moon stand by a row of the expected table of
    /// the current conditions.
    fn sky_of(row: &std::collections::BTreeMap<String, String>) -> SkyNow {
        SkyNow {
            time_of_day: time_of_day(&row["version"]),
            sun_up: row["sun_up"] == "true",
            phase: phase(&row["phase"]),
            moon_up: row["moon_up"] == "true",
        }
    }

    // Each of the 41 conditions at each time of day, with the sun up and
    // down in the half hours of sunrise and sunset, in each phase of the
    // moon and with the moon up and down, gives the file of the expected
    // table of the current conditions and what that file shows. The moon is
    // drawn only in a night file and only while it is up, and a veiled sky
    // shows its night file in a window while the sun is down.
    #[test]
    fn each_current_condition_gives_its_file_by_time_of_day_and_moon() {
        let rows = read_tsv("expected/icons/current.tsv");
        assert_eq!(rows.len(), 3936);
        assert_eq!(rows.len(), Condition::ALL.len() * 6 * 16);
        for row in rows {
            let case = format!(
                "{} {} sun {} {} moon {}",
                row["condition"], row["version"], row["sun_up"], row["phase"], row["moon_up"]
            );
            let (file, shows) = current(condition(&row["condition"]), sky_of(&row));
            assert_eq!(file, row["file"], "{case}");
            assert_eq!(shows.name(), row["shows"], "{case}");
            if shows == Shows::Moon {
                assert!(sky_of(&row).moon_up && !sky_of(&row).sun_up, "{case}");
            }
        }
    }

    // Each row of the expected badge table: the icon file with the badge of
    // its level, ringed in the background of libcosmic's default dark theme
    // or in a sample light background, gives the expected file byte for
    // byte, and the channels of the row give its ring text. The sample light
    // background is not that of libcosmic's light theme: the ring takes the
    // theme's background at run time, so any background gives its ring, and
    // the dark default is the one checked against the theme itself. The
    // levels share three fills: red above `moderate`, amber for it, grey
    // below.
    #[test]
    fn each_icon_with_the_badge_of_each_level_gives_its_file() {
        let rows = read_tsv("expected/icons/badges.tsv");
        assert_eq!(rows.len(), 30);
        let base = cosmic::Theme::dark().cosmic().bg_color();
        assert_eq!(hex_colour(base.red, base.green, base.blue), "#1B1B1B");
        let mut rings = BTreeSet::new();
        for row in &rows {
            let channel = |name: &str| row[name].parse::<f32>().unwrap();
            let channels = (
                channel("ring_red"),
                channel("ring_green"),
                channel("ring_blue"),
            );
            let ring = hex_colour(channels.0, channels.1, channels.2);
            assert_eq!(ring, row["ring"]);
            rings.insert(ring.clone());
            let level = Level::from_name(&row["level"]).unwrap();
            let got = badged(bytes(&row["icon"]).unwrap(), badge_fill(level), &ring);
            let expected =
                std::fs::read(overlay(&format!("expected/icons/badge/{}", row["file"]))).unwrap();
            assert!(got == expected, "{}", row["file"]);
        }
        assert_eq!(rings.len(), 2);
        let fills: BTreeSet<_> = Level::ALL.iter().map(|&l| badge_fill(l)).collect();
        assert_eq!(fills, BTreeSet::from(["#E5484D", "#E9A90F", "#8A8A8A"]));
        assert_eq!(badge_fill(Level::Moderate), "#E9A90F");
        assert_eq!(hex_colour(-0.5, 0.0, 2.0), "#0000FF");
    }

    // Each of the five levels has the large "!" of its colour: the fill is
    // the badge's colour of that level, and the bytes are those of the
    // expected file, whose two layers are drawn in the row's edge and fill.
    // The three colours give three files, red above `moderate`, amber for
    // it and grey below. The bytes are shapes only, with no text element,
    // so no font can change them, and no icon file goes into them.
    #[test]
    fn each_level_gives_the_large_exclamation_mark_of_its_colour() {
        let rows = read_tsv("expected/icons/large.tsv");
        assert_eq!(rows.len(), 5);
        let mut files = BTreeSet::new();
        for row in &rows {
            let level = Level::from_name(&row["level"]).unwrap();
            assert_eq!(badge_fill(level), row["fill"], "{row:?}");
            let expected =
                std::fs::read(overlay(&format!("expected/icons/large/{}", row["file"]))).unwrap();
            let got = large_mark(level);
            assert!(got == expected.as_slice(), "{}", row["file"]);
            let text = std::str::from_utf8(got).unwrap();
            for colour in [&row["fill"], &row["edge"]] {
                assert_eq!(text.matches(&format!("fill=\"{colour}\"")).count(), 2);
            }
            assert!(!text.contains("<text"), "{}", row["file"]);
            assert!(!text.contains("font"), "{}", row["file"]);
            files.insert(row["file"].clone());
        }
        assert_eq!(files.len(), 3);
    }
}
