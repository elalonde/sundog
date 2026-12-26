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

use crate::config::{KEYS, Key, PlaceEntry, Settings};

/// The values that the applet itself wrote, and the writes of them that
/// have not ended yet. A key keeps its values while a write of it is on
/// its way: a reading applied in that time may come before that write
/// lands, and the write, read back later, must still count as the
/// applet's own, or the older of two quick choices would show again for a
/// moment. A key with no write on its way leaves at the next reading
/// applied, and a key whose last write failed leaves at once, since its
/// value will not come back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    /// One pair per key and value written, the key and the settings as
    /// the change left them, from which only that key is read. A key
    /// written with two values has two pairs, since a reading that holds
    /// the older value is the older write coming back. A value written
    /// again adds no pair.
    pub values: Vec<(Key, Settings)>,
    /// For each key of `values`, the number of its last write.
    pub last: Vec<(Key, u64)>,
    /// The writes asked for that have not ended, by number, with the keys
    /// of each.
    pub on_way: Vec<(u64, Vec<Key>)>,
}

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
                written: Written::default(),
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
    /// and asked for its write of this number; the settings hold the
    /// values written.
    Own(u64, Vec<Key>, Settings),
    /// The write of this number ended with its keys in the files.
    Done(u64),
    /// The write of this number ended with an error and wrote nothing.
    Failed(u64),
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
            copy(*key, &self.from, settings);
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
            (Starting { early, mut written }, WatchEvent::Own(number, keys, values)) => {
                written.add(number, keys, &values);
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
                        .filter(|key| !written.holds(*key))
                        .collect(),
                    from: start.clone(),
                };
                match early {
                    Early::None => (
                        Watch {
                            state: Quiet {
                                base: start,
                                written: written.after_applied(),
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
                                    written: written.after_applied(),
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
                            written: written.after_applied(),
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
                WatchEvent::Own(write, keys, values),
            ) => {
                written.add(write, keys, &values);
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
            (Quiet { base, mut written }, WatchEvent::Own(number, keys, values)) => {
                written.add(number, keys, &values);
                (
                    Watch {
                        state: Quiet { base, written },
                        last,
                    },
                    None,
                )
            }
            // The end of a write changes only what the applet wrote, in
            // every state; it applies nothing and starts no timer.
            (mut state, WatchEvent::Done(number)) => {
                state.written_mut().ended(number, true);
                (Watch { state, last }, None)
            }
            (mut state, WatchEvent::Failed(number)) => {
                state.written_mut().ended(number, false);
                (Watch { state, last }, None)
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

impl WatchState {
    /// What the applet wrote, in whichever state the watch is.
    fn written_mut(&mut self) -> &mut Written {
        match self {
            WatchState::Starting { written, .. }
            | WatchState::Quiet { written, .. }
            | WatchState::Waiting { written, .. } => written,
        }
    }
}

impl Written {
    /// Records the values that the write of this number of a change of
    /// the applet wrote to its keys, and the write as on its way. A value
    /// that the key already holds among them is not added again: the
    /// values are kept until a reading is applied, which may not happen
    /// for the whole run when the watch cannot start, and each reading
    /// walks all of them.
    fn add(&mut self, number: u64, keys: Vec<Key>, values: &Settings) {
        for key in &keys {
            let known = self
                .values
                .iter()
                .any(|(own, old)| own == key && same(*key, old, values));
            if !known {
                self.values.push((*key, values.clone()));
            }
            self.last.retain(|(own, _)| own != key);
            self.last.push((*key, number));
        }
        self.on_way.push((number, keys));
    }

    /// Whether the applet wrote `key` and still counts it as its own.
    fn holds(&self, key: Key) -> bool {
        self.values.iter().any(|(own, _)| *own == key)
    }

    /// Whether a write of `key` has not ended.
    fn on_its_way(&self, key: Key) -> bool {
        self.on_way.iter().any(|(_, keys)| keys.contains(&key))
    }

    /// What stays once a reading, or the read at start, has been applied:
    /// the keys with a write on its way, with all their values, since that
    /// write may still come back after it.
    fn after_applied(mut self) -> Written {
        let on_way = std::mem::take(&mut self.on_way);
        let kept = |key: &Key| on_way.iter().any(|(_, keys)| keys.contains(key));
        self.values.retain(|(key, _)| kept(key));
        self.last.retain(|(key, _)| kept(key));
        self.on_way = on_way;
        self
    }

    /// The write of this number ended, with its keys in the files when
    /// `landed`. Its values stay either way, so that the reading of a write
    /// that landed is still the applet's own. A key whose last write
    /// failed, with no other write of it on its way, leaves: its value will
    /// not come back, and another writer's change of it must apply.
    fn ended(&mut self, number: u64, landed: bool) {
        let Some(at) = self.on_way.iter().position(|(own, _)| *own == number) else {
            return;
        };
        let (_, keys) = self.on_way.remove(at);
        if landed {
            return;
        }
        for key in keys {
            let last_failed = self.last.contains(&(key, number));
            if last_failed && !self.on_its_way(key) {
                self.values.retain(|(own, _)| *own != key);
                self.last.retain(|(own, _)| *own != key);
            }
        }
    }
}

/// The keys of `reading` to apply over `base`: each whose value changed,
/// unless the applet wrote that very value itself since the base, since
/// then the reading is that write coming back, or was taken before a
/// later write of the key and would undo it.
fn over(reading: &Settings, base: &Settings, written: &Written) -> Take {
    let keys = KEYS
        .into_iter()
        .filter(|key| !same(*key, reading, base))
        .filter(|key| {
            !written
                .values
                .iter()
                .any(|(own, values)| own == key && same(*key, reading, values))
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
        Key::Latitude => same_coordinate(a.latitude, b.latitude),
        Key::Longitude => same_coordinate(a.longitude, b.longitude),
        Key::Unit => a.unit == b.unit,
        Key::RefreshMinutes => a.refresh_minutes == b.refresh_minutes,
        Key::PlaceName => a.place_name == b.place_name,
        Key::AlertMark => a.alert_mark == b.alert_mark,
        Key::AlertIcon => a.alert_icon == b.alert_icon,
        Key::Clock => a.clock == b.clock,
        Key::DecimalMark => a.decimal_mark == b.decimal_mark,
        Key::Places => {
            a.places.len() == b.places.len()
                && a.places
                    .iter()
                    .zip(&b.places)
                    .all(|(a, b)| same_place(a, b))
        }
        Key::NewPlaceSource => a.new_place_source == b.new_place_source,
        Key::AlertsWithOtherSources => a.alerts_with_other_sources == b.alerts_with_other_sources,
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
        Key::Latitude => into.latitude = from.latitude,
        Key::Longitude => into.longitude = from.longitude,
        Key::Unit => into.unit = from.unit,
        Key::RefreshMinutes => into.refresh_minutes = from.refresh_minutes,
        Key::PlaceName => into.place_name = from.place_name.clone(),
        Key::AlertMark => into.alert_mark = from.alert_mark,
        Key::AlertIcon => into.alert_icon = from.alert_icon,
        Key::Clock => into.clock = from.clock,
        Key::DecimalMark => into.decimal_mark = from.decimal_mark,
        Key::Places => into.places = from.places.clone(),
        Key::NewPlaceSource => into.new_place_source = from.new_place_source.clone(),
        Key::AlertsWithOtherSources => {
            into.alerts_with_other_sources = from.alerts_with_other_sources
        }
    }
}
