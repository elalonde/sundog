//! The user's list of places ("My places") and what each action on it
//! does, worked out without the toolkit or the disk.
//!
//! The list is kept in the key `places`, and the current place stays in
//! `latitude`, `longitude` and `place_name`, which the rest of the applet
//! and an older version read. Two places are the same place when their
//! place texts are equal: the coordinates as requests send them, rounded
//! to 2 decimals, such as `39.74,-104.99`. The list never holds the same
//! place twice, so that a place is never listed twice and choosing it
//! always means one entry.

use serde::Serialize;

use crate::config::{CurrentWrite, KeyWrite, PlaceEntry, PlacesWrite, Settings};
use crate::provider::{self, Area};

/// The most places the list holds; a longer list would not fit the page.
pub const MOST_PLACES: usize = 10;

/// The message of a place that cannot be added because the list is full.
pub const FULL: &str = "My places holds 10 places: remove one to add another";

/// The line shown in place of the rows when the list is empty.
pub const EMPTY: &str = "No places yet: search for one or type its coordinates";

/// The words that stand for a place with no name, in the language in use:
/// the second line of its row, and its name in the About page's lines.
pub fn typed() -> String {
    crate::i18n::fl!("settings-place-typed")
}

/// The place text of an entry, or none for one off the globe.
fn text_of(entry: &PlaceEntry) -> Option<String> {
    entry.place().map(|p| p.text)
}

/// The place text of the current place, when one is set.
fn current_text(settings: &Settings) -> Option<String> {
    settings.place().map(|p| p.text)
}

/// Whether `entry` is the place with the place text `text`. It is never
/// true with no text, so that no entry counts as the current place while
/// none is set, even one that has no place text of its own.
fn is_at(entry: &PlaceEntry, text: Option<&str>) -> bool {
    text.is_some_and(|text| text_of(entry).as_deref() == Some(text))
}

/// The entries of the file that the list keeps: in order, leaving out one
/// off the globe and one whose place text an earlier entry has, and no
/// more than the first `MOST_PLACES`.
fn kept(settings: &Settings) -> Vec<PlaceEntry> {
    let mut list: Vec<PlaceEntry> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for entry in &settings.places {
        if let Some(text) = text_of(entry)
            && !texts.contains(&text)
        {
            texts.push(text);
            list.push(entry.clone());
        }
    }
    list.truncate(MOST_PLACES);
    list
}

/// The list as the page shows it and as the next action writes it back:
/// the entries that the file keeps; then the current place first when no
/// kept entry has its place text, with the name it was chosen with, so
/// that the place of a config from before the list is in it; then again
/// no more than the first `MOST_PLACES`.
///
/// The cut comes before the current place is looked for. A file edited by
/// hand can hold the current place past the tenth entry; cut after the
/// look, that entry was dropped, and the current place was left with no
/// entry, no provider and no area to ask, so its forecast never came.
pub fn my_places(settings: &Settings) -> Vec<PlaceEntry> {
    let mut list = kept(settings);
    if let (Some(text), Some((latitude, longitude))) =
        (current_text(settings), settings.coordinates())
        && !list.iter().any(|entry| is_at(entry, Some(&text)))
    {
        list.insert(
            0,
            PlaceEntry {
                name: settings.place_name.clone(),
                latitude,
                longitude,
                ..PlaceEntry::default()
            },
        );
    }
    list.truncate(MOST_PLACES);
    list
}

/// One row of the list as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    /// The name, or with no name the coordinates, `32.78, -96.80`.
    pub title: String,
    /// The coordinates for a place with a name, else `Typed coordinates`;
    /// the current place's ends with ` · current place`.
    pub subtitle: String,
    /// Whether this is the current place, which the row marks.
    pub current: bool,
}

/// The rows of the list, with the current place marked. With no place
/// set no row is marked.
pub fn rows(list: &[PlaceEntry], settings: &Settings) -> Vec<Row> {
    let current = current_text(settings);
    list.iter()
        .map(|entry| {
            let text = text_of(entry).unwrap_or_default();
            let written = text.replacen(',', ", ", 1);
            let is_current = is_at(entry, current.as_deref());
            let (title, second) = match &entry.name {
                Some(name) => (name.clone(), written),
                None => (written, typed()),
            };
            Row {
                title,
                subtitle: if is_current {
                    crate::i18n::fl!("settings-place-subtitle-current", subtitle = second)
                } else {
                    second
                },
                current: is_current,
            }
        })
        .collect()
}

/// Where the forecast of one place comes from: the default, which gives
/// the provider of the place's area, or a provider that the user named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Default,
    /// The identity text of a provider of this version.
    Named(&'static str),
}

impl Source {
    /// The source that the file's text names, or none when the text names
    /// no provider of this version. No text is the default.
    pub fn of(text: Option<&str>) -> Option<Source> {
        match text {
            None => Some(Source::Default),
            Some(text) => provider::SOURCES
                .iter()
                .find(|s| **s == text)
                .map(|s| Source::Named(s)),
        }
    }

    /// The source as the file writes it: none for the default.
    pub fn text(self) -> Option<&'static str> {
        match self {
            Source::Default => None,
            Source::Named(identity) => Some(identity),
        }
    }
}

/// The source and the area of one entry of the list, held as one state,
/// so that a place is never kept at a provider that has no forecast in
/// its area. Only `source_step` makes or changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceArea {
    pub source: Source,
    pub area: Area,
}

impl SourceArea {
    /// The identity of the provider of the forecast, or none while the
    /// default waits for the area.
    pub fn provider(self) -> Option<&'static str> {
        provider::provider_of(self.source.text(), self.area)
    }

    /// The identity of the provider of the alerts, as the switch
    /// `with_others` of the alerts with other sources gives them.
    pub fn alert_provider(self, with_others: bool) -> Option<&'static str> {
        provider::alert_provider_of(self.provider(), self.area, with_others)
    }

    /// Where the alerts of the place come from, as the popup names it: the
    /// provider of its alerts, or, for a place with a forecast provider
    /// and no alerts, the statement that says so. The statement names the
    /// forecast provider and, inside the area of US alerts, the switch
    /// that would lend them, so it can change while the alert provider
    /// stays none. Nothing with no forecast provider.
    fn alert_source(self, with_others: bool) -> (Option<&'static str>, Option<String>) {
        match (self.provider(), self.alert_provider(with_others)) {
            (Some(forecast), None) => (
                None,
                Some(provider::unsupported_statement(
                    forecast,
                    self.area,
                    with_others,
                )),
            ),
            (_, alerts) => (alerts, None),
        }
    }
}

/// What happens to the source and the area of one entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceEvent<'a> {
    /// The place is added to the list, at the source for new places: none
    /// for the default, or a provider's identity text.
    Added(Option<&'a str>),
    /// The file was read, with this text of `source` and this `area`.
    Read(Option<&'a str>, Area),
    /// The user chose this source in the place's row: none for the
    /// default, or a provider's identity text.
    Chosen(Option<&'a str>),
    /// An answer said whether the place is inside the area. An area that
    /// is not known is no answer and changes nothing.
    AreaAnswered(Area),
}

/// What the rest of the settings say about the entry that a step changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntryOf {
    /// Whether the entry is the current place's.
    pub current: bool,
    /// The switch that lends the alerts of the area's provider to places
    /// with another forecast provider.
    pub with_others: bool,
}

/// What a step asks of the rest of the applet.
///
/// At an answer of the area the refresh starts over when the provider
/// changed. Where the alerts come from it decides itself, by comparing
/// the alert source of the current place before and after the write,
/// and a debug build checks that this comparison gives
/// `alert_provider_changed` of the step. A chosen source reaches the
/// refresh only as new settings, since `act` hands on the write and not
/// these effects; the refresh then finds the change of provider by
/// comparing the provider of the current place before and after, and a
/// debug build checks that this comparison gives `provider_changed` of
/// the step. So the step and the refresh cannot drift apart unseen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceEffects {
    /// The list is written, with the entry as it now is.
    pub write: bool,
    /// The current place has another forecast provider, which is handled
    /// as a change of place: its old provider's round is abandoned.
    pub provider_changed: bool,
    /// The current place keeps its forecast provider, or gets its first
    /// one, but its alerts come from elsewhere: another provider, none,
    /// or with none, a statement of why that now reads differently.
    pub alert_provider_changed: bool,
    /// Why the file's source of the entry was dropped, for the log.
    pub log: Option<String>,
}

/// Whether `source` may serve a place in `area`. This is the one place
/// where a source is checked against the area: the provider whose point
/// request decides the area has no forecast outside it.
fn serves(source: Source, area: Area) -> bool {
    match source {
        Source::Default => true,
        Source::Named(identity) => provider::allowed(identity, area),
    }
}

/// The next state of an entry whose state is `state`, none before the
/// entry was added or read, after `event`, with its effects. An event for
/// an entry that does not exist changes nothing.
pub fn source_step(
    state: Option<SourceArea>,
    event: SourceEvent,
    of: EntryOf,
) -> (Option<SourceArea>, SourceEffects) {
    let mut effects = SourceEffects::default();
    let next = match (state, event) {
        (None, SourceEvent::Added(text)) => {
            // A new place's area is not known yet, so the source for new
            // places is kept until an answer of the area says otherwise.
            effects.write = true;
            let source = Source::of(text);
            // The source for new places is read as none when its text
            // names no provider, so such a text here comes from a caller
            // that skipped that read and would be lost with no log line.
            debug_assert!(source.is_some(), "a new place at the source {text:?}");
            let source = source.unwrap_or(Source::Default);
            SourceArea {
                source,
                area: Area::Unknown,
            }
        }
        // A place that the list holds already is only made current.
        (Some(state), SourceEvent::Added(_)) => state,
        // The file's entry takes the place of the state the entry had,
        // and reading it writes nothing: an older version keeps reading the
        // file as it wrote it. A source that this version cannot use is
        // the default from now on, and the next write of the list says so.
        (_, SourceEvent::Read(text, area)) => match Source::of(text) {
            Some(source) if serves(source, area) => SourceArea { source, area },
            found => {
                let text = text.unwrap_or_default();
                effects.log = Some(match found {
                    None => format!("the source {text:?} names no provider"),
                    Some(_) => {
                        format!("the source {text:?} has no forecast in the area of the place")
                    }
                });
                SourceArea {
                    source: Source::Default,
                    area,
                }
            }
        },
        (None, SourceEvent::Chosen(_) | SourceEvent::AreaAnswered(_)) => return (None, effects),
        (Some(state), SourceEvent::Chosen(text)) => match Source::of(text) {
            // The entry's own source, and a source that cannot serve the
            // place, which the list shows greyed, leave the entry as it is.
            Some(source) if source != state.source && serves(source, state.area) => {
                effects.write = true;
                SourceArea { source, ..state }
            }
            _ => state,
        },
        (Some(state), SourceEvent::AreaAnswered(area)) => {
            if area == Area::Unknown || area == state.area {
                state
            } else {
                effects.write = true;
                // A source that cannot serve the place now that its area
                // is known goes back to the default, in the same write,
                // since its every round would fail with the same answer.
                let source = if serves(state.source, area) {
                    state.source
                } else {
                    Source::Default
                };
                SourceArea { source, area }
            }
        }
    };
    if let Some(before) = state
        && effects.write
        && of.current
    {
        let after = next;
        // An answer that gives a place at the default its first provider
        // is no change of provider: the round that asked the area goes on
        // with that provider instead of starting over.
        let first = matches!(event, SourceEvent::AreaAnswered(_)) && before.provider().is_none();
        effects.provider_changed = !first && after.provider() != before.provider();
        // A place that keeps no alert provider still changes its alert
        // source when it gets its first forecast provider, or when its
        // statement changes, and the popup must then show the new one.
        effects.alert_provider_changed = !effects.provider_changed
            && after.alert_source(of.with_others) != before.alert_source(of.with_others);
    }
    (Some(next), effects)
}

/// The state of an entry of the list. An entry of the settings was read
/// or made by `source_step`, so its source names a provider; any other
/// source is taken as the default, as a read would take it. A debug build
/// stops at any other source, which would name the caller that handed over
/// an entry that no read or step made.
pub fn state_of(entry: &PlaceEntry) -> SourceArea {
    let source = Source::of(entry.source.as_deref());
    debug_assert!(
        source.is_some(),
        "an entry at the source {:?}",
        entry.source
    );
    SourceArea {
        source: source.unwrap_or(Source::Default),
        area: entry.area,
    }
}

/// The effects of choosing the source of `after` for `before`, the same
/// place as the current place, when that choice is what turned `before`
/// into `after`; none when `after` differs from `before` in any other way,
/// as an entry edited in the file may.
pub fn chosen_effects(
    before: &PlaceEntry,
    after: &PlaceEntry,
    with_others: bool,
) -> Option<SourceEffects> {
    if text_of(before) != text_of(after) || before.area != after.area {
        return None;
    }
    let of = EntryOf {
        current: true,
        with_others,
    };
    let chosen = SourceEvent::Chosen(after.source.as_deref());
    match source_step(Some(state_of(before)), chosen, of) {
        (Some(next), effects) if effects.write && next == state_of(after) => Some(effects),
        _ => None,
    }
}

/// Puts `state` into `entry`, in the form the file keeps.
pub fn set_state(entry: &mut PlaceEntry, state: SourceArea) {
    entry.source = state.source.text().map(str::to_owned);
    entry.area = state.area;
}

/// Whether choosing `source` for `entry` would give the entry that source,
/// as the source list draws its entries: a source that cannot serve the
/// place is shown greyed, and its press does nothing.
pub fn may_choose(entry: &PlaceEntry, source: Option<&str>) -> bool {
    let state = state_of(entry);
    let (next, _) = source_step(Some(state), SourceEvent::Chosen(source), EntryOf::default());
    next.map(|next| next.source) == Source::of(source)
}

/// An action on the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Add a place, from a result of the search with its label as its name
    /// or from typed coordinates with no name.
    Add(PlaceEntry),
    /// Make the entry at this index of the list current.
    Choose(usize),
    /// Remove the entry at this index of the list.
    Remove(usize),
    /// A forecast for the current place came with the name of a place
    /// nearby.
    Nearby(String),
    /// Give the entry at this index of the list this source: the identity
    /// text of a provider, or none for the default.
    SetSource(usize, Option<&'static str>),
    /// Make this the source that added places start at.
    SetNewPlaceSource(Option<&'static str>),
}

/// What an action does.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It changes these keys, which are written together.
    Write(PlacesWrite),
    /// It changes this one key alone.
    Key(KeyWrite),
    /// It changes no key, so nothing is written.
    Nothing,
    /// A place could not be added since the list is full; the page shows
    /// `FULL`.
    Full,
}

/// What `action` does to the settings as they are.
pub fn act(settings: &Settings, action: Action) -> Outcome {
    let mut list = my_places(settings);
    match action {
        Action::Add(entry) => {
            let text = text_of(&entry);
            if let Some(listed) = list.iter().find(|e| text_of(e) == text) {
                // A place already listed is made current with its own
                // name, and never listed a second time.
                return make_current(settings, listed);
            }
            if list.len() >= MOST_PLACES {
                return Outcome::Full;
            }
            // A new place starts at the source the user chose for new
            // places, with its area not known, so that the next round asks
            // it.
            let mut entry = entry;
            let added = SourceEvent::Added(settings.new_place_source.as_deref());
            if let (Some(state), _) = source_step(None, added, EntryOf::default()) {
                set_state(&mut entry, state);
            }
            list.push(entry.clone());
            Outcome::Write(PlacesWrite {
                places: Some(list),
                current: CurrentWrite::Set(entry),
            })
        }
        Action::Choose(index) => match list.get(index) {
            Some(entry) => make_current(settings, entry),
            None => Outcome::Nothing,
        },
        Action::Remove(index) => {
            if index >= list.len() {
                return Outcome::Nothing;
            }
            let removed = list.remove(index);
            // Removing the current place leaves the first place that
            // remains current, or no place at all when none remains, so
            // that the forecast never stays on a place that is not listed.
            let current = if is_at(&removed, current_text(settings).as_deref()) {
                match list.first() {
                    Some(first) => CurrentWrite::Set(first.clone()),
                    None => CurrentWrite::Cleared,
                }
            } else {
                CurrentWrite::Kept
            };
            Outcome::Write(PlacesWrite {
                places: Some(list),
                current,
            })
        }
        Action::Nearby(name) => {
            let current = current_text(settings);
            match list.iter_mut().find(|e| is_at(e, current.as_deref())) {
                // Only a place with no name takes the nearby name; the
                // name of the current place stays `None` until the row is
                // next chosen, as the place was typed.
                Some(entry) if entry.name.is_none() => {
                    entry.name = Some(name);
                    Outcome::Write(PlacesWrite {
                        places: Some(list),
                        current: CurrentWrite::Kept,
                    })
                }
                _ => Outcome::Nothing,
            }
        }
        Action::SetSource(index, source) => {
            let Some(entry) = list.get_mut(index) else {
                return Outcome::Nothing;
            };
            let state = state_of(entry);
            let of = entry_of(settings, entry);
            match source_step(Some(state), SourceEvent::Chosen(source), of) {
                (Some(next), effects) if effects.write => {
                    set_state(entry, next);
                    Outcome::Write(PlacesWrite {
                        places: Some(list),
                        current: CurrentWrite::Kept,
                    })
                }
                _ => Outcome::Nothing,
            }
        }
        Action::SetNewPlaceSource(source) => {
            if settings.new_place_source.as_deref() == source {
                Outcome::Nothing
            } else {
                Outcome::Key(KeyWrite::NewPlaceSource(source))
            }
        }
    }
}

/// What the settings say about `entry` for a step of its source.
fn entry_of(settings: &Settings, entry: &PlaceEntry) -> EntryOf {
    EntryOf {
        current: is_at(entry, current_text(settings).as_deref()),
        with_others: settings.alerts_with_other_sources,
    }
}

/// An answer of the area of the place with place text `text`: the write
/// of the list that it makes, with the step's effects, or none when it
/// writes nothing. A place that left the list while its area was asked
/// changes nothing.
pub fn answer_area(
    settings: &Settings,
    text: &str,
    area: Area,
) -> Option<(PlacesWrite, SourceEffects)> {
    let mut list = my_places(settings);
    let entry = list.iter_mut().find(|e| is_at(e, Some(text)))?;
    let of = entry_of(settings, entry);
    match source_step(Some(state_of(entry)), SourceEvent::AreaAnswered(area), of) {
        (Some(next), effects) if effects.write => {
            set_state(entry, next);
            let write = PlacesWrite {
                places: Some(list),
                current: CurrentWrite::Kept,
            };
            Some((write, effects))
        }
        _ => None,
    }
}

/// The entry of the shown list that is the current place, when a place
/// is set.
pub fn current_entry(settings: &Settings) -> Option<PlaceEntry> {
    let current = current_text(settings)?;
    my_places(settings)
        .into_iter()
        .find(|e| is_at(e, Some(&current)))
}

/// The identity of the provider of the current place, or none with no
/// place or while the default waits for the area.
pub fn provider(settings: &Settings) -> Option<&'static str> {
    current_entry(settings)?.provider()
}

/// The place texts of the places whose area the next round asks, in the
/// order it asks them: the current place first, then the others in the
/// order of the list. These are the places whose area is not known; the
/// tests compare them with the expected files, which hold no time.
#[cfg(test)]
pub fn area_asks(settings: &Settings) -> Vec<String> {
    area_asks_when(settings, |_| false)
}

/// The place texts that `area_asks` gives, with each place held outside
/// the area for which `asks_again` holds, in the same order. A place that
/// an answer put outside asks again from time to time, since one fault of
/// the service could otherwise keep a US place on the other provider for
/// good; the settings file keeps no time, so the caller says when.
pub fn area_asks_when(settings: &Settings, asks_again: impl Fn(&str) -> bool) -> Vec<String> {
    let current = current_text(settings);
    let (first, others): (Vec<PlaceEntry>, Vec<PlaceEntry>) = my_places(settings)
        .into_iter()
        .filter(|e| match e.area {
            Area::Unknown => true,
            Area::Outside => text_of(e).is_some_and(|text| asks_again(&text)),
            Area::Inside => false,
        })
        .partition(|e| is_at(e, current.as_deref()));
    first.iter().chain(&others).filter_map(text_of).collect()
}

/// Whether the list shows the current place only because the entries
/// that the file keeps do not hold it, so that the list on screen and the
/// file differ. A current place past the tenth entry of the file counts:
/// its entry is not shown.
fn current_put_first(settings: &Settings) -> bool {
    current_text(settings).is_some_and(|current| {
        !kept(settings)
            .iter()
            .any(|entry| is_at(entry, Some(&current)))
    })
}

/// Makes `entry` the current place: its coordinates and its name are
/// written together, unless the current place already has exactly those.
/// When the current place is on the list only because the file lacks it,
/// the list is written too, as shown; else choosing another row would drop
/// the place that was current from the list though nobody removed it.
fn make_current(settings: &Settings, entry: &PlaceEntry) -> Outcome {
    let same = settings.latitude == Some(entry.latitude)
        && settings.longitude == Some(entry.longitude)
        && settings.place_name == entry.name;
    if same {
        return Outcome::Nothing;
    }
    Outcome::Write(PlacesWrite {
        places: current_put_first(settings).then(|| my_places(settings)),
        current: CurrentWrite::Set(entry.clone()),
    })
}
