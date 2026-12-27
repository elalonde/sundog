//! The user's settings: the place, the unit, the clock, the decimal mark,
//! the refresh interval and how the panel tells of an active alert.
//!
//! The settings live where every COSMIC application keeps its own, one file
//! per key under `~/.config/cosmic/<app ID>/v<version>/`, each holding one
//! RON value. cosmic-config finds that folder and watches it; the keys are
//! read here, so that a missing or broken file takes its default instead of
//! a value from the folder of an older version, whose keys may have meant
//! something else.

use std::path::Path;
use std::sync::Mutex;

use cosmic::cosmic_config::{self, ConfigSet, CosmicConfigEntry};

use crate::provider::{Area, Place};
use crate::system::System;
use crate::texts::{Clock, DecimalMark};
use crate::units::Unit;

/// The version of the settings' layout. It goes up only when a key changes
/// its type or meaning; a new key with a default does not raise it. The
/// values of an older version are never read.
pub const VERSION: u64 = 1;

/// The refresh interval that a missing or broken key gives.
pub const DEFAULT_REFRESH_MINUTES: u32 = 15;

/// Declares the type `Key`, the list `KEYS` and the name of each key from
/// one list, so that a new key cannot be left out of `KEYS`, and every
/// match on a key fails to build until it has the new key's arm.
macro_rules! keys {
    ($($key:ident = $name:literal,)*) => {
        /// A key of the settings. Each key is one file of the settings
        /// folder, named as `Key::name` gives it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Key {
            $($key,)*
        }

        /// Every key, in the order in which the settings are read and
        /// written.
        pub const KEYS: [Key; [$($name),*].len()] = [$(Key::$key),*];

        impl Key {
            /// The name of the key, which is also the name of its file.
            pub fn name(self) -> &'static str {
                match self {
                    $(Key::$key => $name,)*
                }
            }
        }
    };
}

keys! {
    Latitude = "latitude",
    Longitude = "longitude",
    Unit = "unit",
    RefreshMinutes = "refresh_minutes",
    PlaceName = "place_name",
    AlertMark = "alert_mark",
    AlertIcon = "alert_icon",
    Clock = "clock",
    DecimalMark = "decimal_mark",
    Places = "places",
    NewPlaceSource = "new_place_source",
    AlertsWithOtherSources = "alerts_with_other_sources",
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The names of `keys`, as a log line lists them.
fn names(keys: &[Key]) -> String {
    let names: Vec<&str> = keys.iter().map(|key| key.name()).collect();
    names.join(", ")
}

/// One place of the user's list of places, as the key `places` holds it:
/// its name, or none for coordinates typed by hand, and its coordinates
/// as they were chosen, with all their decimals; then the weather service
/// its forecast comes from and whether it is inside the area of the
/// service that covers one country.
///
/// The source and the area are written only when they are not at their
/// default, so that a list with neither is written byte for byte as an
/// older version writes it, and an older version reads every entry.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlaceEntry {
    pub name: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    /// The identity text of the provider chosen for this place, or none
    /// for the default, which the area decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The area of the place by the last answer that said, kept so that it
    /// is asked only until it is known.
    #[serde(default, skip_serializing_if = "is_unknown")]
    pub area: Area,
}

fn is_unknown(area: &Area) -> bool {
    *area == Area::Unknown
}

impl PlaceEntry {
    /// The identity of the provider of this place, or none while the
    /// default waits for the area.
    pub fn provider(&self) -> Option<&'static str> {
        crate::provider::provider_of(self.source.as_deref(), self.area)
    }

    /// The entry as this version reads it: a source that names no provider
    /// of this version, or one that the place's area rules out, is the
    /// default. Gives the reason when the source was dropped.
    fn checked(mut self) -> (PlaceEntry, Option<String>) {
        use crate::places::{EntryOf, SourceEvent, set_state, source_step};
        let read = SourceEvent::Read(self.source.as_deref(), self.area);
        let (state, effects) = source_step(None, read, EntryOf::default());
        if let Some(state) = state {
            set_state(&mut self, state);
        }
        (self, effects.log)
    }

    /// The place that requests use for this entry, when its coordinates
    /// are finite and on the globe; an entry edited by hand off the globe
    /// gives none and is not listed.
    pub fn place(&self) -> Option<Place> {
        crate::provider::on_globe(self.latitude, self.longitude)
            .then(|| Place::new(self.latitude, self.longitude))
    }
}

/// The units the user chose: those of the system's locale, or one of the
/// two sets. Following the system is the default, so that a user who
/// never chose sees the units of the rest of the desktop; a file written
/// by an older version holds `Fahrenheit` or `Celsius` and keeps that
/// choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UnitSetting {
    #[default]
    System,
    Fahrenheit,
    Celsius,
}

impl UnitSetting {
    /// The unit shown: the system's when the setting follows it.
    pub fn applied(self, system: &System) -> Unit {
        match self {
            UnitSetting::System => system.unit,
            UnitSetting::Fahrenheit => Unit::Fahrenheit,
            UnitSetting::Celsius => Unit::Celsius,
        }
    }
}

/// The clock the user chose for every time the applet shows: the panel
/// clock's, or one of the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ClockSetting {
    #[default]
    System,
    TwelveHour,
    TwentyFourHour,
}

impl ClockSetting {
    /// The clock that times are written on: the system's when the setting
    /// follows it.
    pub fn applied(self, system: &System) -> Clock {
        match self {
            ClockSetting::System => system.clock,
            ClockSetting::TwelveHour => Clock::Twelve,
            ClockSetting::TwentyFourHour => Clock::TwentyFour,
        }
    }
}

/// The mark the user chose between the whole part and the decimals of a
/// snow amount: the locale's, or one of the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DecimalMarkSetting {
    #[default]
    System,
    Point,
    Comma,
}

impl DecimalMarkSetting {
    /// The mark that snow amounts are written with: the system's when the
    /// setting follows it.
    pub fn applied(self, system: &System) -> DecimalMark {
        match self {
            DecimalMarkSetting::System => system.decimal_mark,
            DecimalMarkSetting::Point => DecimalMark::Point,
            DecimalMarkSetting::Comma => DecimalMark::Comma,
        }
    }
}

/// How the panel button tells of an active weather alert: by a blink until
/// the user has read every active alert and then a steady "!" badge on the
/// weather icon, by the badge alone, or not at all. What the blink shows
/// is the choice of [`AlertIcon`]: by default a large "!" in place of the
/// weather icon, or else the weather icon with the small badge. An alert
/// counts as read once the popup has been open while it was active.
///
/// A file is read through [`StoredMark`], so that the values an older
/// version wrote still read and a period out of range counts as a broken
/// file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "StoredMark")]
pub enum AlertMark {
    /// While an active alert has not been read, the picture of
    /// [`AlertIcon`] and the plain weather icon show in turn, each for the
    /// given number of seconds; once all of them have been read, the
    /// badged weather icon stays. A blink is hard to miss, and a steady
    /// badge still says that an alert is active. The period is 1 to 5 s.
    Blink(u8),
    /// The badge stays for as long as an alert is active.
    Steady,
    /// No badge; the tooltip and the popup still show the alerts.
    Off,
}

impl Default for AlertMark {
    /// A blink of 2 s: quick enough to catch the eye, slow enough not to
    /// flicker.
    fn default() -> AlertMark {
        AlertMark::Blink(2)
    }
}

impl AlertMark {
    /// The shortest and the longest period of a blink, in seconds.
    pub const BLINK_PERIODS: std::ops::RangeInclusive<u8> = 1..=5;

    /// How long each frame of the blink shows, or none when the mark does
    /// not blink.
    pub fn blink_seconds(self) -> Option<i64> {
        match self {
            AlertMark::Blink(seconds) => Some(i64::from(seconds)),
            AlertMark::Steady | AlertMark::Off => None,
        }
    }
}

/// The text of the file `alert_mark` as it may be found on disk. Besides
/// the values the applet writes, it reads `SlowBlink`, the default of the
/// version before the period became a setting, and `Blink(0)`, a blink of
/// no period.
#[derive(serde::Deserialize)]
enum StoredMark {
    Blink(u8),
    SlowBlink,
    Steady,
    Off,
}

impl TryFrom<StoredMark> for AlertMark {
    type Error = String;

    /// `SlowBlink` reads as today's default, since it was the default then
    /// too: a user who never chose keeps getting the default, and one who
    /// chose a blink still blinks. `Blink(0)` reads as the steady badge it
    /// amounts to. A longer period than 5 s is refused, so the file counts
    /// as broken and the default applies.
    fn try_from(stored: StoredMark) -> Result<AlertMark, String> {
        match stored {
            StoredMark::SlowBlink => Ok(AlertMark::default()),
            StoredMark::Blink(0) => Ok(AlertMark::Steady),
            StoredMark::Blink(n) if AlertMark::BLINK_PERIODS.contains(&n) => {
                Ok(AlertMark::Blink(n))
            }
            StoredMark::Blink(n) => Err(format!(
                "a blink of {n} s is longer than {} s",
                AlertMark::BLINK_PERIODS.end()
            )),
            StoredMark::Steady => Ok(AlertMark::Steady),
            StoredMark::Off => Ok(AlertMark::Off),
        }
    }
}

/// The picture that a blinking alert mark alternates with the plain
/// weather icon. The small "!" badge alone proved too hard to see at a
/// glance, so by default the blink shows a large "!" in place of the
/// weather icon; the badge stays for the steady mark, and a user who
/// prefers a quieter panel can have the badge blink instead.
///
/// Version 1.0 has no such key and ignores the file, so it is added
/// without a new config version, which would drop every other key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AlertIcon {
    /// A large "!" alone, alternating with the weather icon.
    #[default]
    Large,
    /// The weather icon with the small "!" badge, as the blink of 1.0.
    Badge,
}

/// The settings as read. Each field holds the value of its file, or the
/// default when the file is missing or does not read.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub unit: UnitSetting,
    /// The interval as written; the refresh holds it to its bounds.
    pub refresh_minutes: u32,
    /// The name of the place that the place search chose; none for
    /// coordinates typed by hand. It means something only with the place
    /// it was chosen with, so `place_name` gives it only while a place is
    /// set.
    pub place_name: Option<String>,
    pub alert_mark: AlertMark,
    pub alert_icon: AlertIcon,
    pub clock: ClockSetting,
    pub decimal_mark: DecimalMarkSetting,
    /// The user's list of places as the file holds it, before the entries
    /// that cannot be listed are left out. The current place is not taken
    /// from here: it stays in `latitude`, `longitude` and `place_name`,
    /// which an older version reads too.
    pub places: Vec<PlaceEntry>,
    /// The source that a place added to the list starts at: the identity
    /// text of a provider, or none for the default.
    pub new_place_source: Option<String>,
    /// Whether a place in the area of the service that covers one country
    /// gets that service's alerts while its forecast comes from another
    /// provider. On by default, so that a user who never looks at it keeps
    /// every warning the service gives.
    pub alerts_with_other_sources: bool,
}

impl Default for Settings {
    /// No place, since there is no place that suits everyone; the unit,
    /// the clock and the decimal mark of the system, so that the applet
    /// matches the rest of the desktop until the user chooses otherwise.
    fn default() -> Settings {
        Settings {
            latitude: None,
            longitude: None,
            unit: UnitSetting::default(),
            refresh_minutes: DEFAULT_REFRESH_MINUTES,
            place_name: None,
            alert_mark: AlertMark::default(),
            alert_icon: AlertIcon::default(),
            clock: ClockSetting::default(),
            decimal_mark: DecimalMarkSetting::default(),
            places: Vec::new(),
            new_place_source: None,
            alerts_with_other_sources: true,
        }
    }
}

impl Settings {
    /// The place to show the weather for, when both coordinates are set,
    /// finite and on the globe. Any other pair gives no place at all, so
    /// that a typing mistake never sends a request for the wrong spot.
    pub fn place(&self) -> Option<Place> {
        let (latitude, longitude) = self.coordinates()?;
        Some(Place::new(latitude, longitude))
    }

    /// The latitude and longitude of the place as the settings hold them,
    /// not rounded as the requests are, under the same conditions as
    /// `place`. The sun and the moon are worked out from these.
    pub fn coordinates(&self) -> Option<(f64, f64)> {
        let (latitude, longitude) = (self.latitude?, self.longitude?);
        crate::provider::on_globe(latitude, longitude).then_some((latitude, longitude))
    }

    /// The name of the place, when a place is set and has one. Without a
    /// place a name left in the files is ignored.
    pub fn place_name(&self) -> Option<&str> {
        self.place().and(self.place_name.as_deref())
    }

    /// Reads every key from the folder of the current version. Gives the
    /// settings and one message for each key that took its default.
    pub fn read(folder: &Path) -> (Settings, Vec<String>) {
        let mut settings = Settings::default();
        let problems = KEYS
            .iter()
            .filter_map(|key| settings.read_key(folder, *key).err())
            .collect();
        (settings, problems)
    }

    /// Reads one key into its field, or puts the field back to its default
    /// and says why.
    fn read_key(&mut self, folder: &Path, key: Key) -> Result<(), String> {
        let file = folder.join(key.name());
        if QUIET_WHEN_MISSING.contains(&key) && !file.exists() {
            self.take_default(key);
            return Ok(());
        }
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("setting {key}: cannot be read ({e}); using its default"));
        let parsed = text.and_then(|text| {
            let problem =
                |e: ron::error::SpannedError| format!("setting {key}: {e}; using its default");
            match key {
                Key::Latitude => self.latitude = optional(&text).map_err(problem)?,
                Key::Longitude => self.longitude = optional(&text).map_err(problem)?,
                Key::Unit => self.unit = ron::from_str(&text).map_err(problem)?,
                Key::RefreshMinutes => {
                    self.refresh_minutes = ron::from_str(&text).map_err(problem)?
                }
                Key::PlaceName => self.place_name = ron::from_str(&text).map_err(problem)?,
                Key::AlertMark => self.alert_mark = ron::from_str(&text).map_err(problem)?,
                Key::AlertIcon => self.alert_icon = ron::from_str(&text).map_err(problem)?,
                Key::Clock => self.clock = ron::from_str(&text).map_err(problem)?,
                Key::DecimalMark => self.decimal_mark = ron::from_str(&text).map_err(problem)?,
                Key::Places => {
                    let read: Vec<PlaceEntry> = ron::from_str(&text).map_err(problem)?;
                    self.places = read.into_iter().map(checked_entry).collect();
                }
                Key::NewPlaceSource => {
                    // Read as the coordinates are, so that a bare text
                    // written by hand reads as well as `Some(...)`.
                    let source: Option<String> = optional(&text).map_err(problem)?;
                    if let Some(unknown) =
                        source.as_deref().filter(|s| !crate::provider::is_source(s))
                    {
                        return Err(format!(
                            "setting {key}: {unknown:?} names no provider; using its default"
                        ));
                    }
                    self.new_place_source = source;
                }
                Key::AlertsWithOtherSources => {
                    self.alerts_with_other_sources = ron::from_str(&text).map_err(problem)?
                }
            }
            Ok(())
        });
        if parsed.is_err() {
            self.take_default(key);
        }
        parsed
    }

    /// Puts the field of `key` back to its default.
    fn take_default(&mut self, key: Key) {
        let defaults = Settings::default();
        match key {
            Key::Latitude => self.latitude = defaults.latitude,
            Key::Longitude => self.longitude = defaults.longitude,
            Key::Unit => self.unit = defaults.unit,
            Key::RefreshMinutes => self.refresh_minutes = defaults.refresh_minutes,
            Key::PlaceName => self.place_name = defaults.place_name,
            Key::AlertMark => self.alert_mark = defaults.alert_mark,
            Key::AlertIcon => self.alert_icon = defaults.alert_icon,
            Key::Clock => self.clock = defaults.clock,
            Key::DecimalMark => self.decimal_mark = defaults.decimal_mark,
            Key::Places => self.places = defaults.places,
            Key::NewPlaceSource => self.new_place_source = defaults.new_place_source,
            Key::AlertsWithOtherSources => {
                self.alerts_with_other_sources = defaults.alerts_with_other_sources
            }
        }
    }
}

/// The keys that take their defaults with nothing in the log when their
/// files are missing. Each is missing from every config written before the
/// key existed: the choice for new places and the switch of the alerts
/// came after the first configs, and no config of 1.0 has the alert icon,
/// so after the update every user gets the large "!" quietly.
const QUIET_WHEN_MISSING: [Key; 3] = [
    Key::NewPlaceSource,
    Key::AlertsWithOtherSources,
    Key::AlertIcon,
];

/// The lines already logged for a source that was dropped from an entry.
/// The `places` file is read twice at start and again at each change that
/// the watcher sees, and the dropped source stays in the file until the
/// next write of the list, so without this each reading would repeat the
/// same line.
static DROPPED_SOURCES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// An entry of the file as this version uses it, with one log line when
/// its source had to be dropped; the entry itself stays in the list.
fn checked_entry(entry: PlaceEntry) -> PlaceEntry {
    let (entry, why) = entry.checked();
    if let Some(why) = why {
        let place = entry
            .name
            .clone()
            .unwrap_or_else(|| format!("{},{}", entry.latitude, entry.longitude));
        let line = format!("setting places: {place}: {why}; the place uses the default");
        let mut logged = DROPPED_SOURCES.lock().unwrap_or_else(|e| e.into_inner());
        if !logged.contains(&line) {
            crate::log(&line);
            logged.push(line);
        }
    }
    entry
}

/// The file of an optional value, as a coordinate, holds `Some(<value>)`
/// or `None`, as cosmic-config writes it, or the bare value, as a person
/// writes it by hand.
fn optional<T: serde::de::DeserializeOwned>(
    text: &str,
) -> Result<Option<T>, ron::error::SpannedError> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
}

/// The folder of the settings of the current version, as cosmic-config
/// names it.
fn folder(config: &cosmic_config::Config) -> Option<&Path> {
    config.user_path()
}

/// Prints the messages of the keys that took their default.
fn log_problems(problems: &[String]) {
    for problem in problems {
        crate::log(problem);
    }
}

/// How far the two full readings of the settings at start have got. At
/// start the settings are read twice, once by `read_at_start` and once
/// when the watcher starts, in either order. The second of the two logs
/// nothing when it finds the same messages as the first, so that each key
/// that took its default gives one line; every later full reading logs its
/// messages again, since the files may have changed in between.
#[derive(Debug, Default, PartialEq)]
enum StartReadings {
    /// No full reading yet.
    #[default]
    NoneYet,
    /// The first reading at start is done and logged; these are its
    /// messages, for the second reading to compare with.
    FirstDone(Vec<String>),
    /// Both readings at start are done.
    BothDone,
}

impl StartReadings {
    /// The state after a full reading that gave `problems`, and whether
    /// those messages go to the log.
    fn after_reading(self, problems: &[String]) -> (StartReadings, bool) {
        match self {
            StartReadings::NoneYet => (StartReadings::FirstDone(problems.to_vec()), true),
            StartReadings::FirstDone(first) => (StartReadings::BothDone, first != problems),
            StartReadings::BothDone => (StartReadings::BothDone, true),
        }
    }
}

/// The full readings of this run so far, shared by `read_at_start` and the
/// watcher's task.
static START_READINGS: Mutex<StartReadings> = Mutex::new(StartReadings::NoneYet);

/// Logs the messages of a full reading, unless it is the second reading at
/// start and found what the first one logged. `readings` is the state of
/// the readings so far, `START_READINGS` in the applet; a test hands it a
/// state of its own, so that tests that run at once do not meet.
fn log_full_reading(readings: &Mutex<StartReadings>, problems: Vec<String>) {
    let mut readings = readings.lock().unwrap_or_else(|e| e.into_inner());
    let (next, logged) = std::mem::take(&mut *readings).after_reading(&problems);
    *readings = next;
    if logged {
        log_problems(&problems);
    }
}

/// The settings at start, read once without waiting for cosmic-config's
/// watcher. The watcher hands over its first reading only once it watches
/// the folder, and when it cannot (a config folder that cannot be made, no
/// inotify watch left) it ends with no message at all, which would leave
/// the panel waiting for ever. With no config folder the defaults hold,
/// since there are then no files to read. To learn whether the folder can
/// be watched, this starts a watch that does nothing and drops it at once;
/// the watch that hands the applet its changes is its own subscription.
/// When the trial fails it gives one line, since later changes of the
/// files are then not seen.
pub fn read_at_start() -> Settings {
    let config = cosmic_config::Config::new(crate::applet::APP_ID, VERSION);
    if let Ok(config) = &config
        && config.watch(|_, _| {}).is_err()
    {
        crate::log("settings: the folder cannot be watched; changes show after a restart");
    }
    settings_at_start(config)
}

/// The settings at start from cosmic-config's handle of the folder, or the
/// defaults with one line when there is none.
fn settings_at_start(config: Result<cosmic_config::Config, cosmic_config::Error>) -> Settings {
    match config {
        Ok(config) => Settings::get_entry(&config).unwrap_or_else(|(_, settings)| settings),
        Err(e) => {
            crate::log(&format!(
                "settings: no config folder ({e:?}); using the defaults"
            ));
            Settings::default()
        }
    }
}

/// The folder that the applet writes its settings to.
#[derive(Clone, Debug)]
pub enum Folder {
    /// The account's own, where cosmic-config puts it. The tests never
    /// make it, so that no test writes the settings of the account that
    /// runs it.
    #[cfg_attr(test, allow(dead_code))]
    Account,
    /// The settings under another config root, for the tests.
    #[cfg(test)]
    Root(std::path::PathBuf),
}

impl Folder {
    fn open(&self) -> Result<cosmic_config::Config, cosmic_config::Error> {
        match self {
            Folder::Account => cosmic_config::Config::new(crate::applet::APP_ID, VERSION),
            #[cfg(test)]
            Folder::Root(root) => cosmic_config::Config::with_custom_path(
                crate::applet::APP_ID,
                VERSION,
                root.clone(),
            ),
        }
    }
}

/// What a change of the list of places or of the current place does to
/// the current place.
#[derive(Clone, Debug, PartialEq)]
pub enum CurrentWrite {
    /// The current place stays as it is, and its keys are not written.
    Kept,
    /// This entry becomes the current place: its coordinates and its name.
    /// The name is written as `None` rather than left alone when the entry
    /// has none, since cosmic-config cannot remove a key and an old name
    /// would stay with the new place.
    Set(PlaceEntry),
    /// No place is set any more: the three keys are written as `None`.
    Cleared,
}

/// A change of the list of places, of the current place, or of both, to
/// be written to the settings. Every key it changes goes in one
/// transaction, so that the watcher of the settings, here or in another
/// process, never reads the new latitude with the old longitude or the old
/// name, or a list that disagrees with the current place: those are
/// states the user never chose.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacesWrite {
    /// The whole new list, or none when the list stays as it is.
    pub places: Option<Vec<PlaceEntry>>,
    pub current: CurrentWrite,
}

impl PlacesWrite {
    /// The keys that the change writes, in the order it writes them.
    pub fn keys(&self) -> Vec<Key> {
        let mut keys = Vec::new();
        if self.places.is_some() {
            keys.push(Key::Places);
        }
        if self.current != CurrentWrite::Kept {
            keys.extend([Key::Latitude, Key::Longitude, Key::PlaceName]);
        }
        keys
    }

    /// The settings with the change made, as the applet applies them
    /// before the files are written.
    pub fn applied_to(&self, settings: &Settings) -> Settings {
        let mut changed = settings.clone();
        if let Some(places) = &self.places {
            changed.places = places.clone();
        }
        match &self.current {
            CurrentWrite::Kept => {}
            CurrentWrite::Set(entry) => {
                changed.latitude = Some(entry.latitude);
                changed.longitude = Some(entry.longitude);
                changed.place_name = entry.name.clone();
            }
            CurrentWrite::Cleared => {
                changed.latitude = None;
                changed.longitude = None;
                changed.place_name = None;
            }
        }
        changed
    }

    /// Writes the change. This touches the disk, so the applet runs it off
    /// its update. A write that fails leaves the files as they were and
    /// gives one log line; the applet keeps what it applied, and a later
    /// start reads the old values from the files. Gives whether the
    /// change was written.
    pub fn run(&self, folder: &Folder) -> bool {
        self.write_to(folder.open())
    }

    /// Writes the change to the settings that `opened` gives: one `set`
    /// call for each of its keys on one transaction, and one commit.
    /// Gives whether the commit wrote it.
    fn write_to(&self, opened: Result<impl Transactions, cosmic_config::Error>) -> bool {
        let written = opened.and_then(|config| {
            let transaction = config.transaction();
            self.set_keys(&transaction)?;
            config.commit(transaction)
        });
        if let Err(e) = &written {
            crate::log(&format!(
                "settings: the change was not saved; the transaction of {} failed ({e})",
                names(&self.keys())
            ));
        }
        written.is_ok()
    }

    /// The `set` calls of the change, on one transaction.
    fn set_keys(&self, transaction: &impl ConfigSet) -> Result<(), cosmic_config::Error> {
        if let Some(places) = &self.places {
            transaction.set(Key::Places.name(), places)?;
        }
        match &self.current {
            CurrentWrite::Kept => Ok(()),
            CurrentWrite::Set(entry) => {
                transaction.set(Key::Latitude.name(), Some(entry.latitude))?;
                transaction.set(Key::Longitude.name(), Some(entry.longitude))?;
                transaction.set(Key::PlaceName.name(), &entry.name)
            }
            CurrentWrite::Cleared => {
                transaction.set(Key::Latitude.name(), None::<f64>)?;
                transaction.set(Key::Longitude.name(), None::<f64>)?;
                transaction.set(Key::PlaceName.name(), None::<String>)
            }
        }
    }
}

/// Settings that take their changes in transactions: the `set` calls on
/// a transaction are written only by its commit, all together. It stands
/// between a write of the place and cosmic-config, so that the tests can
/// see the transaction and its commit and not only the files.
trait Transactions {
    type Transaction<'a>: ConfigSet
    where
        Self: 'a;

    /// Starts a transaction, which writes nothing until it is committed.
    fn transaction(&self) -> Self::Transaction<'_>;

    /// Writes every `set` call of the transaction.
    fn commit(&self, transaction: Self::Transaction<'_>) -> Result<(), cosmic_config::Error>;
}

impl Transactions for cosmic_config::Config {
    type Transaction<'a> = cosmic_config::ConfigTransaction<'a>;

    fn transaction(&self) -> Self::Transaction<'_> {
        cosmic_config::Config::transaction(self)
    }

    fn commit(&self, transaction: Self::Transaction<'_>) -> Result<(), cosmic_config::Error> {
        transaction.commit()
    }
}

/// Keeps the writes of the settings in the order the applet asked for
/// them. The applet runs each write on a thread of its own, so two writes
/// asked for close together could otherwise land the wrong way round, and
/// an older list of places or an older unit would stay in the files after
/// the user chose a newer one. Each write takes a number when it is asked
/// for; the writes then run one at a time, and a write leaves out every key
/// that a write asked for later has written already. A write that is never
/// run holds up no other.
#[derive(Clone, Debug, Default)]
pub struct WriteOrder(std::sync::Arc<OrderState>);

#[derive(Debug, Default)]
struct OrderState {
    /// The number of the last write asked for. It is kept apart from the
    /// lock that a running write holds, so that the applet's update, which
    /// takes a number, never waits for a slow disk.
    asked: std::sync::atomic::AtomicU64,
    /// The number of the write that last wrote each key. A write holds
    /// this lock while it runs, which keeps the writes one at a time.
    written: Mutex<std::collections::HashMap<Key, u64>>,
}

impl WriteOrder {
    /// The number of a new write, called when the applet asks for it.
    pub fn ticket(&self) -> u64 {
        self.0
            .asked
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1
    }

    /// Runs the write numbered `ticket` of `keys`, which `write` writes
    /// given the keys it may still write; it is not called when none is
    /// left. Gives whether the write ended with its keys in the files:
    /// what `write` gives, or true when none is left, since a later write
    /// has written them all.
    fn run(&self, ticket: u64, keys: &[Key], write: impl FnOnce(&[Key]) -> bool) -> bool {
        let mut written = self.0.written.lock().unwrap_or_else(|e| e.into_inner());
        let fresh: Vec<Key> = keys
            .iter()
            .copied()
            .filter(|key| written.get(key).is_none_or(|&last| last < ticket))
            .collect();
        if fresh.is_empty() {
            return true;
        }
        for key in &fresh {
            written.insert(*key, ticket);
        }
        write(&fresh)
    }

    /// Writes `change` as the write numbered `ticket`. The three keys of
    /// the current place go together, as in one change. Gives whether it
    /// was written, as `run` says.
    pub fn places(&self, ticket: u64, change: &PlacesWrite, folder: &Folder) -> bool {
        self.run(ticket, &change.keys(), |fresh| {
            let newer = PlacesWrite {
                places: change
                    .places
                    .clone()
                    .filter(|_| fresh.contains(&Key::Places)),
                current: if fresh.contains(&Key::Latitude) {
                    change.current.clone()
                } else {
                    CurrentWrite::Kept
                },
            };
            newer.run(folder)
        })
    }

    /// Writes `change` as the write numbered `ticket`, and gives whether
    /// it was written.
    pub fn key(&self, ticket: u64, change: KeyWrite, folder: &Folder) -> bool {
        self.run(ticket, &[change.key()], |_| change.run(folder))
    }

    /// Writes the default of every key as the write numbered `ticket`,
    /// leaving out a key that a later choice of the user has written, and
    /// gives whether they were written.
    pub fn defaults(&self, ticket: u64, folder: &Folder) -> bool {
        self.run(ticket, &KEYS, |fresh| write_defaults(fresh, folder.open()))
    }
}

/// Writes the default of each of `keys` to the settings that `opened`
/// gives, in one transaction, so that the watcher never reads a place
/// with the list of another, or half of the defaults. Every key is
/// written even when its file already holds the default, which replaces a
/// broken or hand-edited file; cosmic-config cannot remove a key, and a
/// written default reads as a missing file does. Gives whether the commit
/// wrote them.
fn write_defaults(keys: &[Key], opened: Result<impl Transactions, cosmic_config::Error>) -> bool {
    let defaults = Settings::default();
    let written = opened.and_then(|config| {
        let transaction = config.transaction();
        for key in keys {
            set_key(&transaction, *key, &defaults)?;
        }
        config.commit(transaction)
    });
    if let Err(e) = &written {
        crate::log(&format!(
            "settings: the defaults were not saved; the transaction of {} failed ({e})",
            names(keys)
        ));
    }
    written.is_ok()
}

/// The `set` call of `key` with its value in `settings`.
fn set_key(
    transaction: &impl ConfigSet,
    key: Key,
    settings: &Settings,
) -> Result<(), cosmic_config::Error> {
    let name = key.name();
    match key {
        Key::Latitude => transaction.set(name, settings.latitude),
        Key::Longitude => transaction.set(name, settings.longitude),
        Key::Unit => transaction.set(name, settings.unit),
        Key::RefreshMinutes => transaction.set(name, settings.refresh_minutes),
        Key::PlaceName => transaction.set(name, &settings.place_name),
        Key::AlertMark => transaction.set(name, settings.alert_mark),
        Key::AlertIcon => transaction.set(name, settings.alert_icon),
        Key::Clock => transaction.set(name, settings.clock),
        Key::DecimalMark => transaction.set(name, settings.decimal_mark),
        Key::Places => transaction.set(name, &settings.places),
        Key::NewPlaceSource => transaction.set(name, &settings.new_place_source),
        Key::AlertsWithOtherSources => transaction.set(name, settings.alerts_with_other_sources),
    }
}

/// A setting other than the place, to be written to the settings. Each is
/// one key on its own, so it needs no transaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyWrite {
    Unit(UnitSetting),
    Clock(ClockSetting),
    DecimalMark(DecimalMarkSetting),
    RefreshMinutes(u32),
    AlertMark(AlertMark),
    /// What the blink of the alert mark alternates with the weather icon.
    AlertIcon(AlertIcon),
    /// The source that an added place starts at, as the identity text of a
    /// provider, or none for the default.
    NewPlaceSource(Option<&'static str>),
    /// Whether a US place gets the US alerts while its forecast comes from
    /// another provider.
    AlertsWithOtherSources(bool),
}

impl KeyWrite {
    /// The key that is written, which is also the name of its file.
    pub fn key(self) -> Key {
        match self {
            KeyWrite::Unit(_) => Key::Unit,
            KeyWrite::Clock(_) => Key::Clock,
            KeyWrite::DecimalMark(_) => Key::DecimalMark,
            KeyWrite::RefreshMinutes(_) => Key::RefreshMinutes,
            KeyWrite::AlertMark(_) => Key::AlertMark,
            KeyWrite::AlertIcon(_) => Key::AlertIcon,
            KeyWrite::NewPlaceSource(_) => Key::NewPlaceSource,
            KeyWrite::AlertsWithOtherSources(_) => Key::AlertsWithOtherSources,
        }
    }

    /// The settings with the change made, as the applet applies them
    /// before the key is written.
    pub fn applied_to(self, settings: &Settings) -> Settings {
        let mut changed = settings.clone();
        match self {
            KeyWrite::Unit(unit) => changed.unit = unit,
            KeyWrite::Clock(clock) => changed.clock = clock,
            KeyWrite::DecimalMark(mark) => changed.decimal_mark = mark,
            KeyWrite::RefreshMinutes(minutes) => changed.refresh_minutes = minutes,
            KeyWrite::AlertMark(mark) => changed.alert_mark = mark,
            KeyWrite::AlertIcon(icon) => changed.alert_icon = icon,
            KeyWrite::NewPlaceSource(source) => {
                changed.new_place_source = source.map(str::to_owned)
            }
            KeyWrite::AlertsWithOtherSources(on) => changed.alerts_with_other_sources = on,
        }
        changed
    }

    /// Writes the key's value as RON: the name of the value, never the
    /// words of its entry on the page, which no reader of the key knows.
    /// As with a place, this touches the disk, so the applet runs it off
    /// its update, and a write that fails gives one log line and leaves
    /// the value the applet applied. Gives whether the key was written.
    pub fn run(self, folder: &Folder) -> bool {
        let name = self.key().name();
        let written = folder.open().and_then(|config| match self {
            KeyWrite::Unit(unit) => config.set(name, unit),
            KeyWrite::Clock(clock) => config.set(name, clock),
            KeyWrite::DecimalMark(mark) => config.set(name, mark),
            KeyWrite::RefreshMinutes(minutes) => config.set(name, minutes),
            KeyWrite::AlertMark(mark) => config.set(name, mark),
            KeyWrite::AlertIcon(icon) => config.set(name, icon),
            KeyWrite::NewPlaceSource(source) => config.set(name, source),
            KeyWrite::AlertsWithOtherSources(on) => config.set(name, on),
        });
        if let Err(e) = &written {
            crate::log(&format!(
                "settings: {key} was not saved; writing the key {key} failed ({e})",
                key = self.key()
            ));
        }
        written.is_ok()
    }
}

/// Lets cosmic-config's watcher hand the applet new settings. The readings
/// themselves are `Settings::read` and `Settings::read_key`, done on the
/// watcher's task, never in the applet's update or view.
impl CosmicConfigEntry for Settings {
    const VERSION: u64 = VERSION;

    fn write_entry(&self, config: &cosmic_config::Config) -> Result<(), cosmic_config::Error> {
        let transaction = config.transaction();
        for key in KEYS {
            set_key(&transaction, key, self)?;
        }
        transaction.commit()
    }

    fn get_entry(
        config: &cosmic_config::Config,
    ) -> Result<Settings, (Vec<cosmic_config::Error>, Settings)> {
        let Some(folder) = folder(config) else {
            crate::log("settings: no config folder; using the defaults");
            return Ok(Settings::default());
        };
        let (settings, problems) = Settings::read(folder);
        log_full_reading(&START_READINGS, problems);
        Ok(settings)
    }

    fn update_keys<T: AsRef<str>>(
        &mut self,
        config: &cosmic_config::Config,
        changed_keys: &[T],
    ) -> (Vec<cosmic_config::Error>, Vec<&'static str>) {
        let Some(folder) = folder(config) else {
            return (Vec::new(), Vec::new());
        };
        let mut changed = Vec::new();
        for key in KEYS {
            if changed_keys.iter().any(|k| k.as_ref() == key.name()) {
                let before = self.clone();
                if let Err(problem) = self.read_key(folder, key) {
                    crate::log(&problem);
                }
                if *self != before {
                    changed.push(key.name());
                }
            }
        }
        (Vec::new(), changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{names_in, scratch};
    use std::sync::Arc;

    /// Cosmic-config's handle of this applet's settings under a made-up
    /// config root, with the folder that it reads and writes, which it
    /// has made.
    fn config_in(root: &Path) -> (cosmic_config::Config, std::path::PathBuf) {
        let config = cosmic_config::Config::with_custom_path(
            crate::applet::APP_ID,
            VERSION,
            root.to_owned(),
        )
        .unwrap();
        let folder = folder(&config).unwrap().to_owned();
        (config, folder)
    }

    // With a config root under target/, the settings live in the applet's
    // folder of version 1. With no key files every key takes its default:
    // no place, 15 minutes, and the unit, the clock and the decimal mark
    // of the system. Each missing file gives one message, except those of
    // the keys in `QUIET_WHEN_MISSING`: nine messages for the twelve keys.
    #[test]
    fn missing_keys_take_their_defaults_in_the_folder_of_version_1() {
        let root = scratch("config-defaults");
        let (config, folder) = config_in(&root);
        assert_eq!(VERSION, 1);
        assert_eq!(folder, root.join("cosmic/io.github.elalonde.sundog/v1"));

        let (settings, problems) = Settings::read(&folder);
        assert_eq!(settings.latitude, None);
        assert_eq!(settings.longitude, None);
        assert_eq!(settings.unit, UnitSetting::System);
        assert_eq!(settings.refresh_minutes, 15);
        assert_eq!(settings.place(), None);
        assert_eq!(settings.place_name, None);
        assert_eq!(settings.alert_mark, AlertMark::Blink(2));
        assert_eq!(settings.clock, ClockSetting::System);
        assert_eq!(settings.decimal_mark, DecimalMarkSetting::System);
        assert_eq!(settings.places, []);
        assert_eq!(problems.len(), 9);
        assert_eq!(Settings::get_entry(&config).unwrap(), Settings::default());
    }

    // The reading at start needs no watcher: from a folder that holds a
    // place and a unit it gives them, and with no config folder at all it
    // gives the defaults, so that the applet starts either way.
    #[test]
    fn the_settings_at_start_are_read_without_the_watcher() {
        let root = scratch("config-start");
        let (config, folder) = config_in(&root);
        std::fs::write(folder.join("latitude"), "Some(39.74)").unwrap();
        std::fs::write(folder.join("longitude"), "Some(-104.99)").unwrap();
        std::fs::write(folder.join("unit"), "Celsius").unwrap();
        let settings = settings_at_start(Ok(config));
        assert_eq!(settings.place().unwrap().text, "39.74,-104.99");
        assert_eq!(settings.unit, UnitSetting::Celsius);

        let none = settings_at_start(Err(cosmic_config::Error::NoConfigDirectory));
        assert_eq!(none, Settings::default());
    }

    // Four full readings that find the same messages, two at start and two
    // later: the first logs them, the second at start logs nothing, and the
    // third and the fourth each log them again. A second reading at start
    // that finds other messages than the first logs them, and so does every
    // reading after it.
    #[test]
    fn only_a_second_reading_at_start_with_the_same_messages_stays_out_of_the_log() {
        let same = ["setting unit: cannot be read; using its default".to_owned()];
        let mut readings = StartReadings::default();
        let mut logged = Vec::new();
        for _ in 0..4 {
            let (next, log) = readings.after_reading(&same);
            readings = next;
            logged.push(log);
        }
        assert_eq!(logged, [true, false, true, true]);
        assert_eq!(readings, StartReadings::BothDone);

        let (readings, first) = StartReadings::default().after_reading(&same);
        let (readings, second) = readings.after_reading(&[]);
        let (readings, third) = readings.after_reading(&[]);
        assert_eq!([first, second, third], [true, true, true]);
        assert_eq!(readings, StartReadings::BothDone);
    }

    // The same four readings through the function that logs them, with a
    // state of the test's own: the log holds the message after the first,
    // the third and the fourth, and nothing after the second. A second
    // reading at start with other messages than the first logs them.
    #[test]
    fn a_full_reading_logs_its_messages_unless_the_second_at_start_repeats_them() {
        let same = vec!["setting unit: cannot be read; using its default".to_owned()];
        let readings = Mutex::new(StartReadings::default());
        crate::take_logged();
        let mut logged = Vec::new();
        for _ in 0..4 {
            log_full_reading(&readings, same.clone());
            logged.push(crate::take_logged());
        }
        assert_eq!(
            logged,
            [same.clone(), Vec::new(), same.clone(), same.clone()]
        );

        let other = vec!["setting place: cannot be read; using its default".to_owned()];
        let readings = Mutex::new(StartReadings::default());
        log_full_reading(&readings, same.clone());
        assert_eq!(crate::take_logged(), same);
        log_full_reading(&readings, other.clone());
        assert_eq!(crate::take_logged(), other);
    }

    // Key files written as cosmic-config writes them read back to their
    // values, and a pair of coordinates in range gives the place.
    #[test]
    fn written_keys_read_back_and_give_the_place() {
        let root = scratch("config-written");
        let (config, folder) = config_in(&root);
        let written = Settings {
            latitude: Some(39.7392),
            longitude: Some(-104.9903),
            unit: UnitSetting::Celsius,
            refresh_minutes: 30,
            place_name: Some("Denver, Colorado, United States".to_owned()),
            alert_mark: AlertMark::Off,
            alert_icon: AlertIcon::Badge,
            clock: ClockSetting::TwentyFourHour,
            decimal_mark: DecimalMarkSetting::Comma,
            places: vec![
                PlaceEntry {
                    name: Some("Denver, Colorado, United States".to_owned()),
                    latitude: 39.7392,
                    longitude: -104.9903,
                    ..PlaceEntry::default()
                },
                PlaceEntry {
                    name: None,
                    latitude: 32.78,
                    longitude: -96.8,
                    ..PlaceEntry::default()
                },
            ],
            new_place_source: None,
            alerts_with_other_sources: false,
        };
        written.write_entry(&config).unwrap();
        let (settings, problems) = Settings::read(&folder);
        assert_eq!(settings, written);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(settings.place().unwrap().text, "39.74,-104.99");
    }

    // A latitude beyond 90 degrees, or a coordinate that is not finite,
    // leaves the applet with no place, though the files themselves read.
    #[test]
    fn a_coordinate_off_the_globe_gives_no_place() {
        let root = scratch("config-range");
        let (_, folder) = config_in(&root);
        std::fs::write(folder.join("longitude"), "Some(-104.99)").unwrap();
        for latitude in ["Some(90.5)", "Some(-91.0)", "Some(inf)", "Some(NaN)"] {
            std::fs::write(folder.join("latitude"), latitude).unwrap();
            let (settings, _) = Settings::read(&folder);
            assert!(settings.latitude.is_some(), "{latitude}");
            assert_eq!(settings.place(), None, "{latitude}");
        }
        std::fs::write(folder.join("latitude"), "Some(-90.0)").unwrap();
        assert!(Settings::read(&folder).0.place().is_some());
        std::fs::write(folder.join("longitude"), "Some(180.01)").unwrap();
        assert_eq!(Settings::read(&folder).0.place(), None);
    }

    // A key file that does not read as its type takes the default of that
    // key alone, with one message that names it; the other keys keep their
    // values. A bare number is read as a set coordinate.
    #[test]
    fn a_broken_key_file_takes_its_default_alone() {
        let root = scratch("config-broken");
        let (_, folder) = config_in(&root);
        std::fs::write(folder.join("latitude"), "39.74").unwrap();
        std::fs::write(folder.join("longitude"), "None").unwrap();
        std::fs::write(folder.join("unit"), "Kelvin").unwrap();
        std::fs::write(folder.join("refresh_minutes"), "-5").unwrap();
        std::fs::write(folder.join("place_name"), "None").unwrap();
        std::fs::write(folder.join("alert_mark"), "Steady").unwrap();
        std::fs::write(folder.join("clock"), "24").unwrap();
        std::fs::write(folder.join("decimal_mark"), "Dot").unwrap();
        std::fs::write(folder.join("places"), "[(name: None, latitude: 39.74").unwrap();
        let (settings, problems) = Settings::read(&folder);
        assert_eq!(settings.latitude, Some(39.74));
        assert_eq!(settings.longitude, None);
        assert_eq!(settings.unit, UnitSetting::System);
        assert_eq!(settings.refresh_minutes, 15);
        assert_eq!(settings.alert_mark, AlertMark::Steady);
        assert_eq!(settings.clock, ClockSetting::System);
        assert_eq!(settings.decimal_mark, DecimalMarkSetting::System);
        assert_eq!(settings.places, []);
        assert_eq!(problems.len(), 5, "{problems:?}");
        assert!(problems[0].starts_with("setting unit:"), "{problems:?}");
        assert!(problems[1].starts_with("setting refresh_minutes:"));
        assert!(problems[2].starts_with("setting clock:"));
        assert!(problems[3].starts_with("setting decimal_mark:"));
        assert!(problems[4].starts_with("setting places:"));
    }

    // The unit of an older version, which knew only `Fahrenheit` and
    // `Celsius`, is kept as the user's explicit choice and does not follow
    // the system; `System` reads as following it. Each value of the clock
    // and of the decimal mark reads as written, and a new value written
    // while the applet runs is read again and reported, so that it applies
    // with no restart. The folder stays that of version 1, since no older
    // file changes its meaning.
    #[test]
    fn the_unit_of_an_older_version_stays_explicit_and_the_new_keys_read() {
        let root = scratch("config-follow-system");
        let (config, folder) = config_in(&root);
        assert_eq!(folder, root.join("cosmic/io.github.elalonde.sundog/v1"));
        let system = System {
            unit: Unit::Celsius,
            clock: Clock::TwentyFour,
            decimal_mark: DecimalMark::Comma,
        };
        for (text, value, applied) in [
            ("Fahrenheit", UnitSetting::Fahrenheit, Unit::Fahrenheit),
            ("Celsius", UnitSetting::Celsius, Unit::Celsius),
            ("System", UnitSetting::System, Unit::Celsius),
        ] {
            std::fs::write(folder.join("unit"), text).unwrap();
            let (settings, _) = Settings::read(&folder);
            assert_eq!(settings.unit, value, "{text}");
            assert_eq!(settings.unit.applied(&system), applied, "{text}");
        }
        for (text, value) in [
            ("System", ClockSetting::System),
            ("TwelveHour", ClockSetting::TwelveHour),
            ("TwentyFourHour", ClockSetting::TwentyFourHour),
        ] {
            std::fs::write(folder.join("clock"), text).unwrap();
            assert_eq!(Settings::read(&folder).0.clock, value, "{text}");
        }
        for (text, value) in [
            ("System", DecimalMarkSetting::System),
            ("Point", DecimalMarkSetting::Point),
            ("Comma", DecimalMarkSetting::Comma),
        ] {
            std::fs::write(folder.join("decimal_mark"), text).unwrap();
            assert_eq!(Settings::read(&folder).0.decimal_mark, value, "{text}");
        }

        let mut settings = Settings::read(&folder).0;
        std::fs::write(folder.join("clock"), "TwelveHour").unwrap();
        std::fs::write(folder.join("decimal_mark"), "Point").unwrap();
        let (_, changed) = settings.update_keys(&config, &["clock", "decimal_mark"]);
        assert_eq!(changed, ["clock", "decimal_mark"]);
        assert_eq!(settings.clock, ClockSetting::TwelveHour);
        assert_eq!(settings.decimal_mark, DecimalMarkSetting::Point);
    }

    // A name written with a place reads back with it; the same name with
    // no place set is ignored, and a file of `None` reads as no name.
    #[test]
    fn the_place_name_counts_only_with_a_place() {
        let root = scratch("config-place-name");
        let (_, folder) = config_in(&root);
        std::fs::write(folder.join("place_name"), r#"Some("Leadville, Colorado")"#).unwrap();
        let (settings, _) = Settings::read(&folder);
        assert_eq!(settings.place_name(), None);
        std::fs::write(folder.join("latitude"), "Some(39.25)").unwrap();
        std::fs::write(folder.join("longitude"), "Some(-106.29)").unwrap();
        let (settings, _) = Settings::read(&folder);
        assert_eq!(settings.place_name(), Some("Leadville, Colorado"));
        std::fs::write(folder.join("place_name"), "None").unwrap();
        let (settings, problems) = Settings::read(&folder);
        assert_eq!(settings.place_name(), None);
        assert!(problems.iter().all(|p| !p.contains("place_name")));
    }

    // The key of the place's name came after the first settings, and a key
    // with a default keeps the layout's version: the settings still live
    // in the folder of version 1, where a place written before the name
    // existed still reads. With a place set, a missing name file and a
    // file of `None` both read as no name, and a broken file takes the
    // default with one message that names the key.
    #[test]
    fn the_place_name_reads_in_the_folder_of_version_1() {
        assert_eq!(VERSION, 1);
        let root = scratch("config-place-name-v1");
        let (_, folder) = config_in(&root);
        assert_eq!(folder, root.join("cosmic/io.github.elalonde.sundog/v1"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("latitude"), "Some(39.25)").unwrap();
        std::fs::write(folder.join("longitude"), "Some(-106.29)").unwrap();

        let (settings, problems) = Settings::read(&folder);
        assert_eq!(settings.place().unwrap().text, "39.25,-106.29");
        assert_eq!(settings.place_name(), None);
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("setting place_name:"))
        );

        // The file's text, the name it gives, and whether it is broken.
        for (text, name, broken) in [
            ("None", None, false),
            (
                r#"Some("Leadville, Colorado")"#,
                Some("Leadville, Colorado"),
                false,
            ),
            (r#"Some("Leadville"#, None, true),
            ("Leadville", None, true),
        ] {
            std::fs::write(folder.join("place_name"), text).unwrap();
            let (settings, problems) = Settings::read(&folder);
            assert_eq!(settings.place_name(), name, "{text}");
            let named = problems.iter().filter(|p| p.contains("place_name")).count();
            assert_eq!(named, usize::from(broken), "{text}: {problems:?}");
        }
    }

    /// A stand-in for the settings that keeps, in order, each transaction
    /// it starts, each `set` call made on a transaction, and each commit.
    /// A write gets it, as it gets the real settings, through
    /// `Transactions`, which has no `set` of its own, so the write has no
    /// way to set a key outside a transaction.
    #[derive(Clone, Default)]
    struct Recorded(Arc<Mutex<Vec<String>>>);

    impl Recorded {
        fn note(&self, event: String) {
            self.0.lock().unwrap().push(event);
        }
    }

    /// A transaction of the stand-in.
    struct RecordedTransaction<'a>(&'a Recorded);

    impl ConfigSet for RecordedTransaction<'_> {
        fn set<T: serde::Serialize>(
            &self,
            key: &str,
            value: T,
        ) -> Result<(), cosmic_config::Error> {
            let text = ron::to_string(&value).unwrap();
            self.0.note(format!("set {key} {text}"));
            Ok(())
        }
    }

    impl Transactions for Recorded {
        type Transaction<'a> = RecordedTransaction<'a>;

        fn transaction(&self) -> RecordedTransaction<'_> {
            self.note("transaction".to_owned());
            RecordedTransaction(self)
        }

        fn commit(&self, _: RecordedTransaction<'_>) -> Result<(), cosmic_config::Error> {
            self.note("commit".to_owned());
            Ok(())
        }
    }

    // A place added to the list is written as one transaction with four
    // `set` calls, the list, the coordinates with all their decimals and
    // the name, and one commit; the stand-in gives the write no way to set
    // a key alone. Written for real, the files read back as that list,
    // place and name. The removal
    // of the last place writes the list and the three keys of the place as
    // `None` in one transaction too, and the files then give no place.
    #[test]
    fn a_new_place_is_four_keys_of_one_transaction() {
        let denver = PlaceEntry {
            name: Some("Denver, Colorado, United States".to_owned()),
            latitude: 39.73915,
            longitude: -104.9847,
            ..PlaceEntry::default()
        };
        let write = PlacesWrite {
            places: Some(vec![denver.clone()]),
            current: CurrentWrite::Set(denver.clone()),
        };
        assert_eq!(
            write.keys(),
            [Key::Places, Key::Latitude, Key::Longitude, Key::PlaceName]
        );
        let recorded = Recorded::default();
        write.write_to(Ok(recorded.clone()));
        assert_eq!(
            *recorded.0.lock().unwrap(),
            [
                "transaction",
                r#"set places [(name:Some("Denver, Colorado, United States"),latitude:39.73915,longitude:-104.9847)]"#,
                "set latitude Some(39.73915)",
                "set longitude Some(-104.9847)",
                r#"set place_name Some("Denver, Colorado, United States")"#,
                "commit",
            ]
        );

        let root = scratch("config-place-write");
        write.run(&Folder::Root(root.clone()));
        let (_, folder) = config_in(&root);
        let (settings, _) = Settings::read(&folder);
        assert_eq!(settings.places, [denver]);
        assert_eq!(settings.latitude, Some(39.73915));
        assert_eq!(settings.longitude, Some(-104.9847));
        assert_eq!(
            settings.place_name(),
            Some("Denver, Colorado, United States")
        );

        let cleared = PlacesWrite {
            places: Some(Vec::new()),
            current: CurrentWrite::Cleared,
        };
        let recorded = Recorded::default();
        cleared.write_to(Ok(recorded.clone()));
        assert_eq!(
            *recorded.0.lock().unwrap(),
            [
                "transaction",
                "set places []",
                "set latitude None",
                "set longitude None",
                "set place_name None",
                "commit",
            ]
        );
        cleared.run(&Folder::Root(root.clone()));
        let (settings, _) = Settings::read(&folder);
        assert_eq!(settings.places, []);
        assert_eq!(settings.place(), None);
        assert_eq!(settings.place_name, None);
        assert_eq!(cleared.applied_to(&settings), settings);
    }

    /// A value of the expected results in the text that cosmic-config
    /// writes for it.
    fn ron_text(value: &serde_json::Value) -> String {
        match value {
            serde_json::Value::Null => "None".to_owned(),
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }

    // A restore of the defaults is one transaction with a `set` call for
    // every key of the settings, each with the value that the expected
    // results give, and one commit, so that the watcher never reads half of
    // the defaults; the stand-in gives the write no way to set a key
    // alone. A key of the expected results that these settings do not have
    // is left out. The value of the alert icon comes from its own table,
    // which gives what a restore of this start writes when no file of the
    // key is there.
    #[test]
    fn the_defaults_are_every_key_of_one_transaction() {
        let case = crate::testing::v02::expected("expected/settings/restore/everything-set.json");
        let mut written = case["written"].as_object().unwrap().clone();
        let icon = crate::testing::v02::read_tsv("expected/settings/restore-alert-icon.tsv")
            .into_iter()
            .find(|row| row["case"] == "everything-set" && row["start"] == "-")
            .unwrap();
        written.insert("alert_icon".to_owned(), icon["written"].clone().into());
        let recorded = Recorded::default();
        write_defaults(&KEYS, Ok(recorded.clone()));

        let mut expected = vec!["transaction".to_owned()];
        for key in KEYS {
            let value = written
                .get(key.name())
                .expect("the expected results name every key");
            expected.push(format!("set {key} {}", ron_text(value)));
        }
        expected.push("commit".to_owned());
        assert_eq!(*recorded.0.lock().unwrap(), expected);
    }

    // The key `alert_mark` lives in the applet's folder of version 1, which
    // the period of the blink leaves as it is, so that no key of an older
    // version is lost. With no file it is a blink of 2 s. Each value the
    // applet writes reads as itself, and choosing it writes the same text.
    // `SlowBlink`, which the older version wrote, reads as the default and
    // `Blink(0)` as the steady badge, both without a log line. A hand-edited
    // `Blink( 3 )` is the same RON value as `Blink(3)` and reads as it,
    // since the file is parsed and not matched as text. A period out
    // of range, a negative or fractional one, or a blink with no period is a
    // broken file: the default with one log line. A new value written while
    // the applet runs is read again and reported as changed, so that it
    // applies with no restart.
    #[test]
    fn the_alert_mark_key_reads_each_value_and_defaults_to_a_blink_of_two_seconds() {
        assert_eq!(VERSION, 1);
        let root = scratch("config-alert-mark");
        let (config, folder) = config_in(&root);
        assert_eq!(folder, root.join("cosmic/io.github.elalonde.sundog/v1"));
        assert_eq!(Settings::default().alert_mark, AlertMark::Blink(2));
        let (settings, _) = Settings::read(&folder);
        assert_eq!(settings.alert_mark, AlertMark::Blink(2));

        let written = [
            ("Blink(1)", AlertMark::Blink(1)),
            ("Blink(2)", AlertMark::Blink(2)),
            ("Blink(3)", AlertMark::Blink(3)),
            ("Blink(4)", AlertMark::Blink(4)),
            ("Blink(5)", AlertMark::Blink(5)),
            ("Steady", AlertMark::Steady),
            ("Off", AlertMark::Off),
        ];
        for (text, value) in written {
            std::fs::remove_file(folder.join("alert_mark")).ok();
            KeyWrite::AlertMark(value).run(&Folder::Root(root.clone()));
            let file = std::fs::read_to_string(folder.join("alert_mark")).unwrap();
            assert_eq!(file, text);
        }
        let older = [
            ("SlowBlink", AlertMark::Blink(2)),
            ("Blink(0)", AlertMark::Steady),
            ("Blink( 3 )", AlertMark::Blink(3)),
        ];
        for (text, value) in written.into_iter().chain(older) {
            std::fs::write(folder.join("alert_mark"), text).unwrap();
            crate::take_logged();
            let (settings, problems) = Settings::read(&folder);
            assert_eq!(settings.alert_mark, value, "{text}");
            assert!(
                problems
                    .iter()
                    .all(|p| !p.starts_with("setting alert_mark")),
                "{text}: {problems:?}"
            );
            let mut again = Settings::default();
            again.update_keys(&config, &["alert_mark"]);
            assert_eq!(again.alert_mark, value, "{text}");
            assert_eq!(crate::take_logged(), Vec::<String>::new(), "{text}");
        }
        for text in ["Blink(6)", "Blink(-1)", "Blink(2.5)", "Blink"] {
            std::fs::write(folder.join("alert_mark"), text).unwrap();
            let mut settings = Settings {
                alert_mark: AlertMark::Off,
                ..Settings::default()
            };
            crate::take_logged();
            settings.update_keys(&config, &["alert_mark"]);
            let logged = crate::take_logged();
            assert_eq!(settings.alert_mark, AlertMark::Blink(2), "{text}");
            assert_eq!(logged.len(), 1, "{text}: {logged:?}");
            assert!(logged[0].starts_with("setting alert_mark:"), "{logged:?}");
        }
        let versions = names_in(root.join("cosmic/io.github.elalonde.sundog"));
        assert_eq!(versions, ["v1"]);

        let mut settings = Settings::read(&folder).0;
        std::fs::write(folder.join("alert_mark"), "Steady").unwrap();
        let (_, changed) = settings.update_keys(&config, &["alert_mark"]);
        assert_eq!(changed, ["alert_mark"]);
        assert_eq!(settings.alert_mark, AlertMark::Steady);

        std::fs::write(folder.join("alert_mark"), "Blinking").unwrap();
        crate::take_logged();
        let (_, changed) = settings.update_keys(&config, &["alert_mark"]);
        let logged = crate::take_logged();
        assert_eq!(changed, ["alert_mark"]);
        assert_eq!(settings.alert_mark, AlertMark::Blink(2));
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert!(logged[0].starts_with("setting alert_mark:"), "{logged:?}");
    }

    // The key `alert_icon` lives in the applet's folder of version 1 beside
    // the other keys, and adding it leaves the version as it is. For each
    // row of the expected table, the row's text written as the file (no
    // file for `-`) reads as the row's value, at start and when the watcher
    // reads the key again, with the row's number of log lines: a missing
    // file is the large mark with no line, since no older config has it,
    // and any text that does not parse as one of the two values, such as
    // `large` in lower case, is a broken file with one line that names the
    // key. Each value written through cosmic-config is its bare name.
    #[test]
    fn the_alert_icon_key_reads_each_text_and_defaults_to_the_large_mark() {
        assert_eq!(VERSION, 1);
        let root = scratch("config-alert-icon");
        let (config, folder) = config_in(&root);
        let file = folder.join("alert_icon");
        assert_eq!(Settings::default().alert_icon, AlertIcon::Large);

        let rows = crate::testing::v02::read_tsv("expected/panel/alert-icon.tsv");
        assert_eq!(rows.len(), 10);
        for row in &rows {
            if row["text"] == "-" {
                std::fs::remove_file(&file).ok();
            } else {
                let text: String = serde_json::from_str(&row["text"]).unwrap();
                std::fs::write(&file, text).unwrap();
            }
            let (value, other) = match row["value"].as_str() {
                "Large" => (AlertIcon::Large, AlertIcon::Badge),
                "Badge" => (AlertIcon::Badge, AlertIcon::Large),
                value => panic!("{value} is not a value of the alert icon"),
            };
            let lines: usize = row["log_lines"].parse().unwrap();

            let (settings, problems) = Settings::read(&folder);
            assert_eq!(settings.alert_icon, value, "{row:?}");
            let own = problems
                .iter()
                .filter(|p| p.starts_with("setting alert_icon:"))
                .count();
            assert_eq!(own, lines, "{row:?}: {problems:?}");

            let mut again = Settings {
                alert_icon: other,
                ..Settings::default()
            };
            crate::take_logged();
            let (_, changed) = again.update_keys(&config, &["alert_icon"]);
            let logged = crate::take_logged();
            assert_eq!(again.alert_icon, value, "{row:?}");
            assert_eq!(changed, ["alert_icon"], "{row:?}");
            assert_eq!(logged.len(), lines, "{row:?}: {logged:?}");
            assert!(
                logged.iter().all(|l| l.starts_with("setting alert_icon:")),
                "{logged:?}"
            );
        }

        for (value, text) in [(AlertIcon::Large, "Large"), (AlertIcon::Badge, "Badge")] {
            let settings = Settings {
                alert_icon: value,
                ..Settings::default()
            };
            settings.write_entry(&config).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        }
        let versions = names_in(root.join("cosmic/io.github.elalonde.sundog"));
        assert_eq!(versions, ["v1"]);
    }

    // Two writes asked for one after the other, run the wrong way round, as
    // two threads can run them: a list and its current place, then a new
    // current place alone, and a unit, then another unit. The files end with
    // the list of the first write, which the second left alone, and with the
    // current place and the unit of the later writes. A write that runs
    // after every key it holds was written later writes nothing.
    #[test]
    fn writes_that_land_out_of_order_keep_the_newest_value_of_each_key() {
        let root = scratch("config-write-order");
        let folder = Folder::Root(root.clone());
        let order = WriteOrder::default();
        let denver = crate::test_places::entry("Denver", 39.74, -104.99);
        let leadville = crate::test_places::leadville();
        let both = PlacesWrite {
            places: Some(vec![denver.clone(), leadville.clone()]),
            current: CurrentWrite::Set(denver),
        };
        let (first, second) = (order.ticket(), order.ticket());
        let chosen = PlacesWrite {
            places: None,
            current: CurrentWrite::Set(leadville.clone()),
        };
        order.places(second, &chosen, &folder);
        order.places(first, &both, &folder);

        let (celsius, fahrenheit) = (order.ticket(), order.ticket());
        order.key(fahrenheit, KeyWrite::Unit(UnitSetting::Fahrenheit), &folder);
        order.key(celsius, KeyWrite::Unit(UnitSetting::Celsius), &folder);

        let (_, config_folder) = config_in(&root);
        let (settings, _) = Settings::read(&config_folder);
        assert_eq!(settings.places.len(), 2);
        assert_eq!(settings.latitude, Some(leadville.latitude));
        assert_eq!(settings.longitude, Some(leadville.longitude));
        assert_eq!(settings.place_name.as_deref(), Some("Leadville"));
        assert_eq!(settings.unit, UnitSetting::Fahrenheit);

        // Stale writes leave the files alone: a place written later is not
        // undone by an older write of only that place.
        let late = order.ticket();
        order.places(
            late,
            &PlacesWrite {
                places: Some(Vec::new()),
                current: CurrentWrite::Cleared,
            },
            &folder,
        );
        order.places(first, &both, &folder);
        let (settings, _) = Settings::read(&config_folder);
        assert_eq!(settings.places, []);
        assert_eq!(settings.place(), None);
    }

    // A write that hangs, as on a slow or stuck disk, is still running when
    // the applet asks for the next write. The new number comes back at once
    // rather than after the hanging write ends, because the applet takes it
    // in its update, which must not wait for a disk.
    #[test]
    fn a_new_write_gets_its_number_while_an_older_write_still_runs() {
        use std::sync::mpsc;
        use std::time::Duration;

        let order = WriteOrder::default();
        let first = order.ticket();
        let (started, has_started) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let writer = {
            let order = order.clone();
            std::thread::spawn(move || {
                order.run(first, &[Key::Unit], |_| {
                    started.send(()).unwrap();
                    released.recv().ok();
                    true
                });
            })
        };
        has_started.recv().unwrap();

        let (numbered, number) = mpsc::channel();
        let asker = {
            let order = order.clone();
            std::thread::spawn(move || numbered.send(order.ticket()).unwrap())
        };
        let got = number.recv_timeout(Duration::from_secs(5));
        release.send(()).unwrap();
        writer.join().unwrap();
        asker.join().unwrap();
        assert_eq!(
            got,
            Ok(first + 1),
            "the number waited for the running write"
        );
    }

    // A changed key file is read again on its own: a new unit is reported
    // as the one changed key, and a key file that breaks goes back to its
    // default rather than keeping its old value.
    #[test]
    fn a_changed_key_is_read_again_and_reported() {
        let root = scratch("config-update");
        let (config, folder) = config_in(&root);
        std::fs::write(folder.join("unit"), "Celsius").unwrap();
        let mut settings = Settings::get_entry(&config).unwrap();
        assert_eq!(settings.unit, UnitSetting::Celsius);

        std::fs::write(folder.join("unit"), "Fahrenheit").unwrap();
        let (_, changed) = settings.update_keys(&config, &["unit", "unknown"]);
        assert_eq!(changed, ["unit"]);
        assert_eq!(settings.unit, UnitSetting::Fahrenheit);

        std::fs::write(folder.join("refresh_minutes"), "30").unwrap();
        settings.update_keys(&config, &["refresh_minutes"]);
        assert_eq!(settings.refresh_minutes, 30);
        std::fs::write(folder.join("refresh_minutes"), "thirty").unwrap();
        let (_, changed) = settings.update_keys(&config, &["refresh_minutes"]);
        assert_eq!(changed, ["refresh_minutes"]);
        assert_eq!(settings.refresh_minutes, 15);
    }
}
