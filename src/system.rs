//! What the desktop says about units, the clock and the decimal mark, for
//! the settings that follow the system.
//!
//! Each of the three settings `unit`, `clock` and `decimal_mark` can be
//! left on "System settings", and then takes its value from here. The unit
//! comes from the measurement locale of the session, the clock from the
//! switch "24-hour time" of COSMIC's panel clock, and the decimal mark from
//! the numeric locale. Each choice is a plain function of what was read, so
//! that the tests pass the inputs and never depend on the locale or the
//! desktop of the account that runs them.

use cosmic::cosmic_config::{self, ConfigGet, CosmicConfigEntry};

use crate::popup::{Clock, DecimalMark};
use crate::units::Unit;

/// The values that the settings on "System settings" take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct System {
    pub unit: Unit,
    pub clock: Clock,
    pub decimal_mark: DecimalMark,
}

impl Default for System {
    /// What a system that says nothing gives: Fahrenheit, the default of
    /// the first version, kept so that such a system still shows the unit
    /// it showed before; the 12-hour clock, which is the panel clock's own
    /// default; and the point.
    fn default() -> System {
        System {
            unit: Unit::Fahrenheit,
            clock: Clock::Twelve,
            decimal_mark: DecimalMark::Point,
        }
    }
}

impl System {
    /// The unit and the decimal mark of the session's locale, read once.
    /// The clock starts on 12 hours; the watch of the panel clock's
    /// settings hands over the real one as soon as it has read it.
    ///
    /// This must run before the applet starts any thread: the decimal mark
    /// is read through `setlocale`, which changes the locale of the whole
    /// process for a moment.
    pub fn read_at_start() -> System {
        let variable =
            |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
        System {
            unit: unit_of_locale(
                variable("LC_ALL").as_deref(),
                variable("LC_MEASUREMENT").as_deref(),
                variable("LANG").as_deref(),
            ),
            clock: Clock::Twelve,
            decimal_mark: mark_of_radix(radix_character().as_deref()),
        }
    }
}

/// The unit of the measurement locale, from the values of `LC_ALL`,
/// `LC_MEASUREMENT` and `LANG` (none for a variable that is not set). The
/// first one that is set and not empty names the locale, in the order in
/// which the C library looks at them. A locale of the territory `US` uses
/// Fahrenheit, as the C library's US measurement does, and any other
/// territory Celsius. A locale with no territory, such as `C`, `POSIX` or
/// `en`, says nothing of the units, and gives Fahrenheit: the default of
/// the first version, kept so that such a locale still shows the unit it
/// showed before.
pub fn unit_of_locale(
    lc_all: Option<&str>,
    lc_measurement: Option<&str>,
    lang: Option<&str>,
) -> Unit {
    let locale = [lc_all, lc_measurement, lang]
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty());
    match locale.and_then(territory) {
        Some("US") | None => Unit::Fahrenheit,
        Some(_) => Unit::Celsius,
    }
}

/// The territory of a locale name such as `en_US.UTF-8` or `sr_RS@latin`:
/// the letters after the first `_`, up to a `.`, an `@` or the end.
fn territory(locale: &str) -> Option<&str> {
    let (_, rest) = locale.split_once('_')?;
    let end = rest.find(['.', '@']).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// The clock of the panel clock's switch "24-hour time": on gives the
/// 24-hour clock; off, or no value that reads, the 12-hour clock.
pub fn clock_of_panel(military_time: Option<bool>) -> Clock {
    match military_time {
        Some(true) => Clock::TwentyFour,
        Some(false) | None => Clock::Twelve,
    }
}

/// The decimal mark of the numeric locale's radix character: a comma gives
/// the comma; a point, an empty text, no locale, or any other character
/// gives the point, the mark of every number the forecast service sends.
pub fn mark_of_radix(radix: Option<&str>) -> DecimalMark {
    match radix {
        Some(",") => DecimalMark::Comma,
        _ => DecimalMark::Point,
    }
}

/// The radix character of the numeric locale that the session names. A
/// program starts in the plain C locale whatever the session says, so the
/// session's locale is put in place for the one call that reads the
/// character and the C locale goes back right after, so that no other
/// number the applet reads or writes changes its form.
fn radix_character() -> Option<String> {
    // SAFETY: the applet has started no thread yet (`read_at_start` runs
    // first in `main`), so nothing else reads the locale while it changes.
    // The text that `setlocale` and `nl_langinfo` return is copied before
    // the next call, which may overwrite it.
    unsafe {
        let before = libc::setlocale(libc::LC_NUMERIC, std::ptr::null());
        let before = (!before.is_null()).then(|| std::ffi::CStr::from_ptr(before).to_owned());
        let radix = if libc::setlocale(libc::LC_NUMERIC, c"".as_ptr()).is_null() {
            None
        } else {
            let text = libc::nl_langinfo(libc::RADIXCHAR);
            (!text.is_null()).then(|| {
                std::ffi::CStr::from_ptr(text)
                    .to_string_lossy()
                    .into_owned()
            })
        };
        let restore = before.unwrap_or_else(|| c"C".to_owned());
        libc::setlocale(libc::LC_NUMERIC, restore.as_ptr());
        radix
    }
}

/// The application ID of COSMIC's panel clock, whose settings hold the
/// switch "24-hour time". The applet only reads them, under the name and
/// version that the panel clock offers to other programs.
pub const PANEL_CLOCK_ID: &str = "com.system76.CosmicAppletTime";

/// The key of the switch "24-hour time" in the panel clock's settings.
const MILITARY_TIME: &str = "military_time";

/// The clock that the panel clock's settings give, as their watch reads
/// it. It is never written: the applet has no say over the panel clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelClock(pub Clock);

impl PanelClock {
    /// Reads the switch from the panel clock's settings. A missing key, or
    /// one that does not read as on or off, counts as off.
    pub fn read(config: &cosmic_config::Config) -> PanelClock {
        PanelClock(clock_of_panel(config.get::<bool>(MILITARY_TIME).ok()))
    }
}

impl CosmicConfigEntry for PanelClock {
    const VERSION: u64 = 1;

    /// The panel clock's settings belong to the panel clock, so this
    /// writes nothing.
    fn write_entry(&self, _config: &cosmic_config::Config) -> Result<(), cosmic_config::Error> {
        Ok(())
    }

    fn get_entry(
        config: &cosmic_config::Config,
    ) -> Result<PanelClock, (Vec<cosmic_config::Error>, PanelClock)> {
        Ok(PanelClock::read(config))
    }

    fn update_keys<T: AsRef<str>>(
        &mut self,
        config: &cosmic_config::Config,
        changed_keys: &[T],
    ) -> (Vec<cosmic_config::Error>, Vec<&'static str>) {
        if !changed_keys.iter().any(|k| k.as_ref() == MILITARY_TIME) {
            return (Vec::new(), Vec::new());
        }
        let before = *self;
        *self = PanelClock::read(config);
        let changed = if *self == before {
            Vec::new()
        } else {
            vec![MILITARY_TIME]
        };
        (Vec::new(), changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::scratch;
    use crate::testing::v02::read_tsv;
    use std::sync::mpsc;
    use std::time::Duration;

    /// One input of the table of system values: a JSON string, or `-` for
    /// a value that is not there.
    fn input_value(text: &str) -> Option<String> {
        (text != "-").then(|| serde_json::from_str(text).unwrap())
    }

    // Each row of the table of system values goes to its function with its
    // inputs as written there, so the test reads no environment variable,
    // no locale and no panel setting of the account that runs it. The unit
    // rows set `LC_ALL`, `LC_MEASUREMENT` and `LANG` in that order, among
    // them a measurement locale that wins over `LANG` and locales with no
    // territory; the clock rows give the panel clock's switch; the mark
    // rows give the numeric locale's radix character.
    #[test]
    fn each_row_of_the_system_values_gives_its_value() {
        let rows = read_tsv("expected/settings/system.tsv");
        let mut rules = std::collections::BTreeMap::<String, usize>::new();
        for row in &rows {
            let (rule, input, value) = (&row["rule"], &row["input"], &row["value"]);
            *rules.entry(rule.clone()).or_default() += 1;
            let got = match rule.as_str() {
                "unit" => {
                    let parts: Vec<Option<String>> = input.split('|').map(input_value).collect();
                    let [lc_all, lc_measurement, lang] = parts.as_slice() else {
                        panic!("{input}");
                    };
                    match unit_of_locale(
                        lc_all.as_deref(),
                        lc_measurement.as_deref(),
                        lang.as_deref(),
                    ) {
                        Unit::Fahrenheit => "fahrenheit",
                        Unit::Celsius => "celsius",
                    }
                }
                "clock" => {
                    let military = (input != "-").then(|| input.parse::<bool>().unwrap());
                    match clock_of_panel(military) {
                        Clock::Twelve => "12",
                        Clock::TwentyFour => "24",
                    }
                }
                "mark" => match mark_of_radix(input_value(input).as_deref()) {
                    DecimalMark::Point => "point",
                    DecimalMark::Comma => "comma",
                },
                other => panic!("unknown rule {other}"),
            };
            assert_eq!(got, value, "{rule} {input}");
        }
        assert!(
            rules["unit"] >= 10 && rules["clock"] == 3 && rules["mark"] >= 4,
            "{rules:?}"
        );
    }

    // A panel clock's settings folder under target/, as cosmic-config
    // finds it for the panel clock's ID and version 1. With no key file
    // it gives the 12-hour clock. While the applet's watch of the folder
    // runs, the panel clock writes its switch on: the watch reads the new
    // value and reports it as changed, with no restart; a later value that
    // is not a boolean reads as the 12-hour clock.
    #[test]
    fn a_write_of_the_panel_clock_switch_is_seen_by_the_watch() {
        let root = scratch("panel-clock");
        let config = cosmic_config::Config::with_custom_path(
            PANEL_CLOCK_ID,
            PanelClock::VERSION,
            root.clone(),
        )
        .unwrap();
        let folder = root.join("cosmic").join(PANEL_CLOCK_ID).join("v1");
        assert_eq!(config.user_path(), Some(folder.as_path()));
        assert_eq!(
            PanelClock::get_entry(&config).unwrap(),
            PanelClock(Clock::Twelve)
        );

        let (sender, received) = mpsc::channel();
        let watched = std::sync::Mutex::new(PanelClock::get_entry(&config).unwrap());
        let _watcher = config
            .watch(move |config, keys| {
                let mut clock = watched.lock().unwrap();
                let (_, changed) = clock.update_keys(config, keys);
                if !changed.is_empty() {
                    let _ = sender.send(*clock);
                }
            })
            .unwrap();
        let wait = || {
            received
                .recv_timeout(Duration::from_secs(10))
                .expect("the watch saw the write")
        };

        std::fs::write(folder.join(MILITARY_TIME), "true").unwrap();
        assert_eq!(wait(), PanelClock(Clock::TwentyFour));
        std::fs::write(folder.join(MILITARY_TIME), "\"yes\"").unwrap();
        assert_eq!(wait(), PanelClock(Clock::Twelve));
    }

    // The territory of a locale name ends at its encoding or its modifier,
    // and a name with no `_` has none.
    #[test]
    fn the_territory_is_read_up_to_the_encoding_or_the_modifier() {
        assert_eq!(territory("en_US.UTF-8"), Some("US"));
        assert_eq!(territory("sr_RS@latin"), Some("RS"));
        assert_eq!(territory("de_DE"), Some("DE"));
        assert_eq!(territory("C.UTF-8"), None);
        assert_eq!(territory("en"), None);
    }
}
