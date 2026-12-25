//! Tests of the step function of the watch of the settings: each move of
//! the step function from each state, and each move it must never make,
//! checked on the step function alone with settings made in the test.

use super::watch::{Early, Take, Watch, WatchEffect, WatchEvent, WatchState, Written, same};
use crate::config::{
    AlertIcon, AlertMark, ClockSetting, DecimalMarkSetting, KEYS, Key, PlaceEntry, Settings,
    UnitSetting,
};

/// The config as last read: Denver, in Fahrenheit.
fn base() -> Settings {
    Settings {
        unit: UnitSetting::Fahrenheit,
        ..crate::refresh::tests::denver_settings()
    }
}

/// Settings that differ from `base` in every key.
fn other() -> Settings {
    Settings {
        latitude: Some(39.25),
        longitude: Some(-106.29),
        unit: UnitSetting::Celsius,
        refresh_minutes: 60,
        place_name: Some("Leadville".to_owned()),
        alert_mark: AlertMark::Steady,
        alert_icon: AlertIcon::Badge,
        clock: ClockSetting::TwentyFourHour,
        decimal_mark: DecimalMarkSetting::Comma,
        places: vec![crate::test_places::leadville()],
        new_place_source: Some("another-source".to_owned()),
        alerts_with_other_sources: false,
    }
}

/// A reading of another writer's change of the unit to Celsius and of the
/// interval to 30 minutes.
fn reading() -> Settings {
    Settings {
        unit: UnitSetting::Celsius,
        refresh_minutes: 30,
        ..base()
    }
}

fn with_unit(unit: UnitSetting) -> Settings {
    Settings { unit, ..base() }
}

fn starting(early: Early, written: &Written) -> Watch {
    Watch {
        state: WatchState::Starting {
            early,
            written: written.clone(),
        },
        last: 3,
    }
}

fn quiet(base: Settings, written: &Written) -> Watch {
    Watch {
        state: WatchState::Quiet {
            base,
            written: written.clone(),
        },
        last: 3,
    }
}

fn waiting(reading: Settings, number: u64, written: &Written) -> Watch {
    Watch {
        state: WatchState::Waiting {
            base: base(),
            reading,
            number,
            written: written.clone(),
        },
        last: 3,
    }
}

fn take(from: Settings, keys: &[Key]) -> Take {
    Take {
        from,
        keys: keys.to_vec(),
    }
}

fn apply(takes: Vec<Take>) -> Option<WatchEffect> {
    Some(WatchEffect::Apply(takes))
}

/// One content of the written values, with what a read at start of
/// `base` and the reading of `reading` over `base` then take.
struct WrittenCase {
    name: &'static str,
    written: Written,
    start_keys: Vec<Key>,
    reading_keys: Vec<Key>,
}

/// The written values that each move is checked with: none; two values of `unit`;
/// and every key, at values that differ from the base. With every key
/// written, the reading's Celsius is a written value and is skipped, while
/// its 30 minutes are none and apply.
fn written_cases() -> Vec<WrittenCase> {
    let every: Written = KEYS.into_iter().map(|key| (key, other())).collect();
    vec![
        WrittenCase {
            name: "none written",
            written: Vec::new(),
            start_keys: KEYS.to_vec(),
            reading_keys: vec![Key::Unit, Key::RefreshMinutes],
        },
        WrittenCase {
            name: "two units written",
            written: vec![
                (Key::Unit, with_unit(UnitSetting::Celsius)),
                (Key::Unit, with_unit(UnitSetting::System)),
            ],
            start_keys: KEYS.into_iter().filter(|key| *key != Key::Unit).collect(),
            reading_keys: vec![Key::RefreshMinutes],
        },
        WrittenCase {
            name: "every key written",
            written: every,
            start_keys: Vec::new(),
            reading_keys: vec![Key::RefreshMinutes],
        },
    ]
}

/// The written values after an own change of `unit` to System: one more
/// pair, unless they already hold System for `unit`.
fn plus_unit(written: &Written) -> Written {
    let mut more = written.clone();
    let system = (Key::Unit, with_unit(UnitSetting::System));
    if !more.contains(&system) {
        more.push(system);
    }
    more
}

// Each move of the step function, from each state it holds for, with no
// value written, with two written values of `unit` and with every key
// written: the step gives the move's next state and its effect, the timer
// with its number, the takes of settings to apply, or nothing. The last
// reading had the number 3 before each step.
#[test]
fn each_move_gives_its_next_state_and_its_effect() {
    let r = reading();
    let r2 = Settings {
        refresh_minutes: 45,
        ..base()
    };
    let unit = || WatchEvent::Own(vec![Key::Unit], with_unit(UnitSetting::System));
    for case in written_cases() {
        let k = &case.written;
        let earlies = [
            ("no reading", Early::None),
            ("a reading waiting", Early::Waiting(r.clone(), 3)),
            ("a reading settled", Early::Settled(r.clone())),
        ];
        let mut moves: Vec<(String, Watch, WatchEvent, Watch, Option<WatchEffect>)> = Vec::new();
        for (held, early) in &earlies {
            moves.push((
                format!("a reading before the read at start, with {held}"),
                starting(early.clone(), k),
                WatchEvent::Reading(r2.clone()),
                Watch {
                    last: 4,
                    ..starting(Early::Waiting(r2.clone(), 4), k)
                },
                Some(WatchEffect::Timer(4)),
            ));
            moves.push((
                format!("an old quiet time before the read at start, with {held}"),
                starting(early.clone(), k),
                WatchEvent::QuietTime(2),
                starting(early.clone(), k),
                None,
            ));
            moves.push((
                format!("an own change before the read at start, with {held}"),
                starting(early.clone(), k),
                unit(),
                starting(early.clone(), &plus_unit(k)),
                None,
            ));
        }
        moves.extend([
            (
                "the quiet time of a reading before the read at start".to_owned(),
                starting(Early::Waiting(r.clone(), 3), k),
                WatchEvent::QuietTime(3),
                starting(Early::Settled(r.clone()), k),
                None,
            ),
            (
                "the read at start with no reading".to_owned(),
                starting(Early::None, k),
                WatchEvent::Start(base()),
                quiet(base(), &Vec::new()),
                apply(vec![take(base(), &case.start_keys)]),
            ),
            (
                "the read at start while a reading waits".to_owned(),
                starting(Early::Waiting(r.clone(), 3), k),
                WatchEvent::Start(base()),
                waiting(r.clone(), 3, k),
                apply(vec![take(base(), &case.start_keys)]),
            ),
            (
                "the read at start after a settled reading".to_owned(),
                starting(Early::Settled(r.clone()), k),
                WatchEvent::Start(base()),
                quiet(r.clone(), &Vec::new()),
                apply(vec![
                    take(base(), &case.start_keys),
                    take(r.clone(), &case.reading_keys),
                ]),
            ),
            (
                "a reading while none waits".to_owned(),
                quiet(base(), k),
                WatchEvent::Reading(r.clone()),
                Watch {
                    last: 4,
                    ..waiting(r.clone(), 4, k)
                },
                Some(WatchEffect::Timer(4)),
            ),
            (
                "a newer reading while one waits".to_owned(),
                waiting(r.clone(), 3, k),
                WatchEvent::Reading(r2.clone()),
                Watch {
                    last: 4,
                    ..waiting(r2.clone(), 4, k)
                },
                Some(WatchEffect::Timer(4)),
            ),
            (
                "the quiet time of the reading that waits".to_owned(),
                waiting(r.clone(), 3, k),
                WatchEvent::QuietTime(3),
                quiet(r.clone(), &Vec::new()),
                apply(vec![take(r.clone(), &case.reading_keys)]),
            ),
            (
                "an old quiet time while a reading waits".to_owned(),
                waiting(r.clone(), 3, k),
                WatchEvent::QuietTime(2),
                waiting(r.clone(), 3, k),
                None,
            ),
            (
                "a quiet time while none waits".to_owned(),
                quiet(base(), k),
                WatchEvent::QuietTime(3),
                quiet(base(), k),
                None,
            ),
            (
                "an own change while a reading waits".to_owned(),
                waiting(r.clone(), 3, k),
                unit(),
                waiting(r.clone(), 3, &plus_unit(k)),
                None,
            ),
            (
                "an own change while none waits".to_owned(),
                quiet(base(), k),
                unit(),
                quiet(base(), &plus_unit(k)),
                None,
            ),
            (
                "a second read at start while none waits".to_owned(),
                quiet(base(), k),
                WatchEvent::Start(other()),
                quiet(base(), k),
                None,
            ),
            (
                "a second read at start while a reading waits".to_owned(),
                waiting(r.clone(), 3, k),
                WatchEvent::Start(other()),
                waiting(r.clone(), 3, k),
                None,
            ),
        ]);
        for (label, from, event, next, effect) in moves {
            let (got, got_effect) = from.step(event);
            assert_eq!(got, next, "{label}, {}", case.name);
            assert_eq!(got_effect, effect, "{label}, {}", case.name);
        }
    }
}

/// Plays the applet's part around the step function: an own change is
/// applied to the settings at once and told to the watch, and the takes
/// of an effect are applied to the settings in order.
struct Applet {
    watch: Watch,
    settings: Settings,
    timers: Vec<u64>,
}

impl Applet {
    fn new() -> Applet {
        Applet {
            watch: Watch::default(),
            settings: Settings::default(),
            timers: Vec::new(),
        }
    }

    /// Steps the watch and does what it asks; true when it applied
    /// anything.
    fn event(&mut self, event: WatchEvent) -> bool {
        let (watch, effect) = std::mem::take(&mut self.watch).step(event);
        self.watch = watch;
        match effect {
            None => false,
            Some(WatchEffect::Timer(number)) => {
                self.timers.push(number);
                false
            }
            Some(WatchEffect::Apply(takes)) => {
                for take in takes {
                    take.apply_to(&mut self.settings);
                }
                true
            }
        }
    }

    fn choose_unit(&mut self, unit: UnitSetting) {
        self.settings.unit = unit;
        let written = self.settings.clone();
        assert!(!self.event(WatchEvent::Own(vec![Key::Unit], written)));
    }

    /// A reading and the end of its quiet time; true when it applied.
    fn reading(&mut self, reading: Settings) -> bool {
        self.event(WatchEvent::Reading(reading));
        let number = *self.timers.last().unwrap();
        self.event(WatchEvent::QuietTime(number))
    }

    fn started(base: Settings) -> Applet {
        let mut applet = Applet::new();
        assert!(applet.event(WatchEvent::Start(base.clone())));
        assert_eq!(applet.settings, base);
        applet
    }
}

// Before the read at start, a reading and its quiet time apply nothing;
// the read at start then applies its settings and the reading after them.
#[test]
fn nothing_applies_before_the_read_at_start() {
    let mut applet = Applet::new();
    assert!(!applet.reading(reading()));
    assert_eq!(applet.settings, Settings::default());
    assert!(applet.event(WatchEvent::Start(base())));
    assert_eq!(applet.settings, reading());
    assert!(matches!(applet.watch.state, WatchState::Quiet { .. }));
}

// The quiet time of an earlier reading applies nothing, and a reading
// applies nothing before its own quiet time ends: only the last one
// applies, once, at its quiet time.
#[test]
fn only_the_quiet_time_of_the_last_reading_applies_it() {
    let mut applet = Applet::started(base());
    assert!(!applet.event(WatchEvent::Reading(with_unit(UnitSetting::Celsius))));
    assert!(!applet.event(WatchEvent::Reading(reading())));
    assert_eq!(applet.timers, [1, 2]);
    assert_eq!(applet.settings, base());
    assert!(!applet.event(WatchEvent::QuietTime(1)));
    assert_eq!(applet.settings, base());
    assert!(applet.event(WatchEvent::QuietTime(2)));
    assert_eq!(applet.settings, reading());
    assert!(!applet.event(WatchEvent::QuietTime(2)));
}

// From a base at Fahrenheit, the user chooses Celsius and then System. A
// reading that holds Fahrenheit, taken before both, and one that holds
// Celsius, the first write coming back, each leave System. A read at
// start that holds Fahrenheit, after a choice of Celsius made before it
// answered, leaves Celsius.
#[test]
fn a_value_the_applet_wrote_never_undoes_its_newer_choice() {
    for old in [UnitSetting::Fahrenheit, UnitSetting::Celsius] {
        let mut applet = Applet::started(base());
        applet.choose_unit(UnitSetting::Celsius);
        applet.choose_unit(UnitSetting::System);
        assert!(applet.reading(with_unit(old)));
        assert_eq!(applet.settings.unit, UnitSetting::System, "{old:?}");
    }

    let mut applet = Applet::new();
    applet.choose_unit(UnitSetting::Celsius);
    assert!(applet.event(WatchEvent::Start(base())));
    assert_eq!(applet.settings.unit, UnitSetting::Celsius);
    assert_eq!(applet.settings.latitude, base().latitude);
}

// After a choice of Celsius, whose write may have failed, a reading that
// still holds Fahrenheit is applied; a later reading that changes only
// the interval then applies the interval and leaves the chosen unit.
#[test]
fn a_reading_applies_only_the_keys_changed_since_the_last_one() {
    let mut applet = Applet::started(base());
    applet.choose_unit(UnitSetting::Celsius);
    assert!(applet.reading(base()));
    assert_eq!(applet.settings.unit, UnitSetting::Celsius);
    let longer = Settings {
        refresh_minutes: 30,
        ..base()
    };
    assert!(applet.reading(longer));
    assert_eq!(applet.settings.refresh_minutes, 30);
    assert_eq!(applet.settings.unit, UnitSetting::Celsius);
}

// Another writer's change of the interval and of the list of places is
// applied, both keys. After a choice of Celsius, the first reading
// applied, which holds System from another writer, applies System: only
// a value that the applet wrote itself is skipped.
#[test]
fn every_change_by_another_writer_applies() {
    let mut applet = Applet::started(base());
    let changed = Settings {
        refresh_minutes: 30,
        places: other().places,
        ..base()
    };
    assert!(applet.reading(changed.clone()));
    assert_eq!(applet.settings, changed);

    let mut applet = Applet::started(base());
    applet.choose_unit(UnitSetting::Celsius);
    assert!(applet.reading(with_unit(UnitSetting::System)));
    assert_eq!(applet.settings.unit, UnitSetting::System);
}

// A config folder with no file of the alert icon starts the applet at the
// large mark. Another writer then writes `Badge` to the file, and the
// reading of the folder applies that key alone at the end of its quiet
// time; `Large` written back applies the same way, with no restart.
#[test]
fn a_new_file_of_the_alert_icon_applies_with_no_restart() {
    let folder = crate::testing::scratch("watch-alert-icon");
    let (start, _) = Settings::read(&folder);
    assert_eq!(start.alert_icon, AlertIcon::Large);
    let mut applet = Applet::started(start.clone());
    for (text, value) in [("Badge", AlertIcon::Badge), ("Large", AlertIcon::Large)] {
        std::fs::write(folder.join("alert_icon"), text).unwrap();
        let (reading, _) = Settings::read(&folder);
        let before = applet.settings.clone();
        assert!(applet.reading(reading), "{text}");
        assert_eq!(applet.settings.alert_icon, value, "{text}");
        for key in KEYS.into_iter().filter(|k| *k != Key::AlertIcon) {
            assert!(same(key, &applet.settings, &before), "{text}: {key}");
        }
    }
}

// An own change, in each state, keeps the base, the reading that waits and
// its number, starts no timer and applies nothing.
#[test]
fn an_own_change_only_adds_its_values() {
    let none = Vec::new();
    let own = || WatchEvent::Own(vec![Key::Unit], with_unit(UnitSetting::System));
    for (from, next) in [
        (
            starting(Early::Waiting(reading(), 3), &none),
            starting(Early::Waiting(reading(), 3), &plus_unit(&none)),
        ),
        (quiet(base(), &none), quiet(base(), &plus_unit(&none))),
        (
            waiting(reading(), 3, &none),
            waiting(reading(), 3, &plus_unit(&none)),
        ),
    ] {
        assert_eq!(from.step(own()), (next, None));
    }
}

// Choices of Celsius, System and Celsius again, then a restore of every
// key twice, all with no reading applied, keep one written value per key
// and value: Celsius and System for the unit, and one value of each key
// for the restores, the defaults' unit being System already.
#[test]
fn a_value_written_again_adds_nothing() {
    let mut watch = quiet(base(), &Vec::new());
    for unit in [
        UnitSetting::Celsius,
        UnitSetting::System,
        UnitSetting::Celsius,
    ] {
        watch = watch
            .step(WatchEvent::Own(vec![Key::Unit], with_unit(unit)))
            .0;
    }
    let defaults = Settings::default();
    assert_eq!(defaults.unit, UnitSetting::System);
    for _ in 0..2 {
        watch = watch
            .step(WatchEvent::Own(KEYS.to_vec(), defaults.clone()))
            .0;
    }

    let mut expected = vec![
        (Key::Unit, with_unit(UnitSetting::Celsius)),
        (Key::Unit, with_unit(UnitSetting::System)),
    ];
    expected.extend(
        KEYS.into_iter()
            .filter(|key| *key != Key::Unit)
            .map(|key| (key, defaults.clone())),
    );
    assert_eq!(watch, quiet(base(), &expected));
}

// The numbers of the timers rise with each reading over the run, before
// and after the read at start and after a quiet time has passed.
#[test]
fn the_numbers_of_the_timers_rise() {
    let mut applet = Applet::new();
    applet.event(WatchEvent::Reading(reading()));
    applet.event(WatchEvent::QuietTime(1));
    applet.event(WatchEvent::Reading(base()));
    applet.event(WatchEvent::Start(base()));
    applet.event(WatchEvent::Reading(reading()));
    applet.event(WatchEvent::QuietTime(3));
    applet.event(WatchEvent::Reading(base()));
    applet.event(WatchEvent::Reading(reading()));
    assert_eq!(applet.timers, [1, 2, 3, 4, 5]);
    assert_eq!(applet.watch.last, 5);
}

// A second answer of the read at start changes nothing, whether a reading
// waits or not.
#[test]
fn a_second_read_at_start_changes_nothing() {
    let mut applet = Applet::started(base());
    assert!(!applet.event(WatchEvent::Start(other())));
    assert_eq!(applet.settings, base());
    applet.event(WatchEvent::Reading(reading()));
    let before = applet.watch.clone();
    assert!(!applet.event(WatchEvent::Start(other())));
    assert_eq!(applet.watch, before);
    assert_eq!(applet.settings, base());
}

// Each key of the config is read and copied by its own field: a take of
// one key from settings that differ in every key changes that key alone.
// A base and a reading that both hold coordinates that are not a number,
// in the place and in its entry of the list, differ only in the interval:
// the end of the quiet time applies the interval alone, since a value that
// is not a number is the same as itself.
#[test]
fn each_key_is_taken_alone() {
    for key in KEYS {
        assert!(!same(key, &base(), &other()), "{key}");
        let mut settings = base();
        take(other(), &[key]).apply_to(&mut settings);
        for each in KEYS {
            let from = if each == key { other() } else { base() };
            assert!(same(each, &settings, &from), "{key} {each}");
        }
    }

    let not_a_number = Settings {
        latitude: Some(f64::NAN),
        longitude: Some(f64::NAN),
        places: vec![PlaceEntry {
            latitude: f64::NAN,
            longitude: f64::NAN,
            ..PlaceEntry::default()
        }],
        ..base()
    };
    let reading = Settings {
        refresh_minutes: 30,
        ..not_a_number.clone()
    };
    let (waits, _) = quiet(not_a_number, &Vec::new()).step(WatchEvent::Reading(reading));
    // The keys of the take are compared alone: settings that hold a value
    // that is not a number never equal each other by `==`.
    let keys: Vec<Vec<Key>> = match waits.step(WatchEvent::QuietTime(4)).1 {
        Some(WatchEffect::Apply(takes)) => takes.into_iter().map(|t| t.keys).collect(),
        effect => panic!("{effect:?}"),
    };
    assert_eq!(keys, vec![vec![Key::RefreshMinutes]]);
}
