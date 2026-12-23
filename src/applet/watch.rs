//! What the applet does with the readings of the watch of its config, and
//! when: one state and one step function, which the applet's update calls
//! for each reading, each end of a quiet time, the read of the settings at
//! start, and each change that the applet makes to the config itself.
//!
//! Two failures shaped it. A reading applied before the read at start
//! started a round before the alerts that the user has read were known, so
//! an alert already read blinked again; so nothing is applied until that
//! read answers. And a reading applied whole, when it was taken before the
//! user's choice and delivered after it, undid the choice in memory, also
//! when the write of the choice failed and no newer reading came; so a
//! reading applies only the keys that changed since the config was last
//! read, and never a value of a key that the applet wrote itself since
//! then, which is that write coming back.

use crate::config::{KEYS, PlaceEntry, Settings};

/// The name of a key of the config, as `KEYS` gives it.
pub type Key = &'static str;

/// The values that the applet itself wrote since the config was last
/// read: one pair per key and value written, the key and the settings as
/// the change left them, from which only that key is read. A key written
/// with two values has two pairs, since a reading that holds the older
/// value is the older write coming back. A value written again adds no
/// pair.
pub type Written = Vec<(Key, Settings)>;

/// A reading of the watch while the read at start has not answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Early {
    /// No reading came.
    None,
    /// The reading, and its number, waits for its quiet time.
    Waiting(Settings, u64),
    /// The quiet time of the reading has passed; it waits for the read at
    /// start, which is applied before it.
    Settled(Settings),
}

/// Where the watch stands. The base is the config as the applet last read
/// it: the read at start, or the last reading applied. A change that the
/// applet makes itself never changes the base, since its write may fail
/// and leave the files as the base says.
#[derive(Clone, Debug, PartialEq)]
pub enum WatchState {
    /// The read at start has not answered, and nothing is applied.
    Starting { early: Early, written: Written },
    /// No reading waits.
    Quiet { base: Settings, written: Written },
    /// The reading of this number waits for its quiet time.
    Waiting {
        base: Settings,
        reading: Settings,
        number: u64,
        written: Written,
    },
}

/// The state with the number of the last reading, which only rises over
/// the run, so that the quiet time of an earlier reading never applies a
/// later one.
#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub state: WatchState,
    pub last: u64,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch {
            state: WatchState::Starting {
                early: Early::None,
                written: Vec::new(),
            },
            last: 0,
        }
    }
}

/// What can happen to the watch.
#[derive(Clone, Debug, PartialEq)]
pub enum WatchEvent {
    /// The settings read at start answered, or the defaults when the
    /// thread that read them failed.
    Start(Settings),
    /// The watch read the config after a change of its files.
    Reading(Settings),
    /// The quiet time after the reading of this number has passed.
    QuietTime(u64),
    /// The applet changed these keys itself, applied the change at once
    /// and asked for its write; the settings hold the values written.
    Own(Vec<Key>, Settings),
}

/// Some keys of the settings to take from `from`; every other key keeps
/// the value that the applet holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub from: Settings,
    pub keys: Vec<Key>,
}

impl Take {
    /// Copies the keys of the take into `settings`.
    pub fn apply_to(&self, settings: &mut Settings) {
        for key in &self.keys {
            copy(key, &self.from, settings);
        }
    }
}

/// What a step asks the applet to do.
#[derive(Clone, Debug, PartialEq)]
pub enum WatchEffect {
    /// Start the quiet time of the reading of this number.
    Timer(u64),
    /// Apply these takes, in order, to the applet's settings, as one
    /// change.
    Apply(Vec<Take>),
}

impl Watch {
    /// The state after `event`, and what the applet must do for it.
    pub fn step(self, event: WatchEvent) -> (Watch, Option<WatchEffect>) {
        use WatchState::{Quiet, Starting, Waiting};
        let Watch { state, last } = self;
        let next = last + 1;
        match (state, event) {
            (Starting { written, .. }, WatchEvent::Reading(reading)) => (
                Watch {
                    state: Starting {
                        early: Early::Waiting(reading, next),
                        written,
                    },
                    last: next,
                },
                Some(WatchEffect::Timer(next)),
            ),
            (
                Starting {
                    early: Early::Waiting(reading, number),
                    written,
                },
                WatchEvent::QuietTime(passed),
            ) if passed == number => (
                // Nothing is applied before the read at start; the reading
                // waits for it.
                Watch {
                    state: Starting {
                        early: Early::Settled(reading),
                        written,
                    },
                    last,
                },
                None,
            ),
            (Starting { early, mut written }, WatchEvent::Own(keys, values)) => {
                add(&mut written, keys, &values);
                (
                    Watch {
                        state: Starting { early, written },
                        last,
                    },
                    None,
                )
            }
            (Starting { early, written }, WatchEvent::Start(start)) => {
                let first = Take {
                    keys: KEYS
                        .into_iter()
                        .filter(|key| !holds(&written, key))
                        .collect(),
                    from: start.clone(),
                };
                match early {
                    Early::None => (
                        Watch {
                            state: Quiet {
                                base: start,
                                written: Vec::new(),
                            },
                            last,
                        },
                        Some(WatchEffect::Apply(vec![first])),
                    ),
                    Early::Waiting(reading, number) => (
                        Watch {
                            state: Waiting {
                                base: start,
                                reading,
                                number,
                                written,
                            },
                            last,
                        },
                        Some(WatchEffect::Apply(vec![first])),
                    ),
                    Early::Settled(reading) => {
                        let then = over(&reading, &start, &written);
                        (
                            Watch {
                                state: Quiet {
                                    base: reading,
                                    written: Vec::new(),
                                },
                                last,
                            },
                            Some(WatchEffect::Apply(vec![first, then])),
                        )
                    }
                }
            }
            (Quiet { base, written }, WatchEvent::Reading(reading))
            | (Waiting { base, written, .. }, WatchEvent::Reading(reading)) => (
                Watch {
                    state: Waiting {
                        base,
                        reading,
                        number: next,
                        written,
                    },
                    last: next,
                },
                Some(WatchEffect::Timer(next)),
            ),
            (
                Waiting {
                    base,
                    reading,
                    number,
                    written,
                },
                WatchEvent::QuietTime(passed),
            ) if passed == number => {
                let take = over(&reading, &base, &written);
                (
                    Watch {
                        state: Quiet {
                            base: reading,
                            written: Vec::new(),
                        },
                        last,
                    },
                    Some(WatchEffect::Apply(vec![take])),
                )
            }
            (
                Waiting {
                    base,
                    reading,
                    number,
                    mut written,
                },
                WatchEvent::Own(keys, values),
            ) => {
                add(&mut written, keys, &values);
                (
                    Watch {
                        state: Waiting {
                            base,
                            reading,
                            number,
                            written,
                        },
                        last,
                    },
                    None,
                )
            }
            (Quiet { base, mut written }, WatchEvent::Own(keys, values)) => {
                add(&mut written, keys, &values);
                (
                    Watch {
                        state: Quiet { base, written },
                        last,
                    },
                    None,
                )
            }
            // The quiet time of a reading that a later one replaced, or
            // that was already applied, and a second answer of the read at
            // start, which answers once: a late one would put back the
            // config of the start.
            (state, WatchEvent::QuietTime(_)) | (state, WatchEvent::Start(_)) => {
                (Watch { state, last }, None)
            }
        }
    }
}

/// Records the values that a change of the applet wrote to its keys. A
/// value that the key already holds among them is not added again: the
/// values are kept until a reading is applied, which may not happen for
/// the whole run when the watch cannot start or every write fails, and
/// each reading walks all of them.
fn add(written: &mut Written, keys: Vec<Key>, values: &Settings) {
    for key in keys {
        let known = written
            .iter()
            .any(|(own, old)| *own == key && same(key, old, values));
        if !known {
            written.push((key, values.clone()));
        }
    }
}

/// Whether the applet wrote `key` since the config was last read.
fn holds(written: &Written, key: Key) -> bool {
    written.iter().any(|(own, _)| *own == key)
}

/// The keys of `reading` to apply over `base`: each whose value changed,
/// unless the applet wrote that very value itself since the base, since
/// then the reading is that write coming back, or was taken before a
/// later write of the key and would undo it.
fn over(reading: &Settings, base: &Settings, written: &Written) -> Take {
    let keys = KEYS
        .into_iter()
        .filter(|key| !same(key, reading, base))
        .filter(|key| {
            !written
                .iter()
                .any(|(own, values)| own == key && same(key, reading, values))
        })
        .collect();
    Take {
        from: reading.clone(),
        keys,
    }
}

/// Whether `a` and `b` hold the same value of `key`.
pub fn same(key: Key, a: &Settings, b: &Settings) -> bool {
    match key {
        "latitude" => same_coordinate(a.latitude, b.latitude),
        "longitude" => same_coordinate(a.longitude, b.longitude),
        "unit" => a.unit == b.unit,
        "refresh_minutes" => a.refresh_minutes == b.refresh_minutes,
        "place_name" => a.place_name == b.place_name,
        "alert_mark" => a.alert_mark == b.alert_mark,
        "alert_icon" => a.alert_icon == b.alert_icon,
        "clock" => a.clock == b.clock,
        "decimal_mark" => a.decimal_mark == b.decimal_mark,
        "places" => {
            a.places.len() == b.places.len()
                && a.places
                    .iter()
                    .zip(&b.places)
                    .all(|(a, b)| same_place(a, b))
        }
        "new_place_source" => a.new_place_source == b.new_place_source,
        "alerts_with_other_sources" => a.alerts_with_other_sources == b.alerts_with_other_sources,
        // Every name of `KEYS` has its arm above, which a test checks.
        _ => true,
    }
}

/// Whether two coordinates are the same value, compared by their bits.
/// With `==` a value that is not a number never equals itself, so a config
/// file that holds one would differ from the base at every reading and be
/// applied again each time; after a failed write of a place, a later
/// change of any other key would then undo the user's choice. By bits, 0.0
/// and -0.0 differ, which at worst applies a value equal to the one held.
fn same_coordinate(a: Option<f64>, b: Option<f64>) -> bool {
    a.map(f64::to_bits) == b.map(f64::to_bits)
}

/// Whether two entries of the list of places are the same, with their
/// coordinates compared by their bits as in `same_coordinate`. The entry
/// is taken apart field by field, so that a new field fails to compile
/// here until it is compared.
fn same_place(a: &PlaceEntry, b: &PlaceEntry) -> bool {
    let PlaceEntry {
        name,
        latitude,
        longitude,
        source,
        area,
    } = a;
    *name == b.name
        && same_coordinate(Some(*latitude), Some(b.latitude))
        && same_coordinate(Some(*longitude), Some(b.longitude))
        && *source == b.source
        && *area == b.area
}

/// Copies the value of `key` from `from` into `into`.
fn copy(key: Key, from: &Settings, into: &mut Settings) {
    match key {
        "latitude" => into.latitude = from.latitude,
        "longitude" => into.longitude = from.longitude,
        "unit" => into.unit = from.unit,
        "refresh_minutes" => into.refresh_minutes = from.refresh_minutes,
        "place_name" => into.place_name = from.place_name.clone(),
        "alert_mark" => into.alert_mark = from.alert_mark,
        "alert_icon" => into.alert_icon = from.alert_icon,
        "clock" => into.clock = from.clock,
        "decimal_mark" => into.decimal_mark = from.decimal_mark,
        "places" => into.places = from.places.clone(),
        "new_place_source" => into.new_place_source = from.new_place_source.clone(),
        "alerts_with_other_sources" => {
            into.alerts_with_other_sources = from.alerts_with_other_sources
        }
        // Every name of `KEYS` has its arm above, which a test checks.
        _ => {}
    }
}
