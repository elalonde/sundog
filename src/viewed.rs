//! The alerts that the user has read, so that the panel's alert mark stops
//! blinking for them, also after a restart.
//!
//! An alert counts as read once the user has had the popup open while it
//! was active, since the popup is where the alerts are shown: opening the
//! popup reads every active alert of the current place, and so does a new
//! alert list of that place that arrives while the popup is open. Opening
//! an alert's full statement reads it too, though the popup is open then
//! and it is read already. The tooltip reads nothing, so that a glance at
//! the panel does not silence a warning. The set holds the IDs that the
//! weather service gives its
//! alerts. An update of an alert comes with a new ID, so it is not read and
//! blinks again. Each ID is kept with the place of the alert list that last
//! held it, written as the requests write it (`39.74,-104.99`), so that a
//! new list of one place drops only the IDs of that place: an alert read at
//! home does not blink again after a look at another town.
//!
//! The set is kept in `viewed-alerts.json` in the cache folder, beside the
//! cache files but not one of them. With no cache folder it lives in memory
//! only.

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;

/// The name of the file in the cache folder.
pub const FILE_NAME: &str = "viewed-alerts.json";

/// The format mark of the file, which tells it apart from any other JSON
/// file, a cache file among them.
const FORMAT: &str = "sundog-viewed";

/// The version of the file's layout. A file of another version is not
/// read, since its fields may mean something else.
const VERSION: u64 = 1;

/// The most IDs the set keeps; the oldest go first. A place rarely has
/// more than a handful of alerts, and each new list drops the IDs of its
/// place that it no longer holds, so the bound only matters for a broken
/// or foreign file, which it keeps from filling the memory.
pub const MAX_IDS: usize = 100;

/// The longest ID that the file holds, in bytes. A weather service ID has
/// about 50. A longer one stays in memory only, so its alert blinks again
/// after a restart.
const MAX_ID_BYTES: usize = 1024;

/// The longest place text that the file holds, in bytes; a place text has
/// about 14.
const MAX_PLACE_BYTES: usize = 64;

/// The largest file that is read, in bytes: 256 KiB.
const MAX_FILE_BYTES: u64 = 262_144;

/// One read alert: its ID, and the place of the alert list that last held
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: String,
    pub place: String,
}

/// The read alerts, in the order they were read, the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Viewed {
    entries: Vec<Entry>,
}

impl Viewed {
    #[cfg(test)]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn contains(&self, id: &str) -> bool {
        self.entries.iter().any(|entry| entry.id == id)
    }

    /// The alert `id`, of the alert list of `place`, was read: the popup
    /// showed it, or its full statement was opened. A new ID goes last, and
    /// past the bound the oldest are dropped. Gives whether the set
    /// changed.
    pub fn insert(&mut self, id: &str, place: &str) -> bool {
        if self.contains(id) {
            return false;
        }
        self.entries.push(Entry {
            id: id.to_owned(),
            place: place.to_owned(),
        });
        if self.entries.len() > MAX_IDS {
            let extra = self.entries.len() - MAX_IDS;
            self.entries.drain(..extra);
        }
        true
    }

    /// Each alert of `ids`, of the alert list of `place`, was read. The IDs
    /// are looked up one at a time, in the order of `ids`: each one that is
    /// not in the set at its turn goes last, and the set is then cut back
    /// to its bound by dropping the oldest. So an ID of `ids` that a new ID
    /// before it pushed out comes back, last; when `ids` holds no more IDs
    /// than the bound, every ID that the call adds is in the set after it.
    /// An ID that was already in the set keeps its place, so a new ID after
    /// it in `ids` can still push it out, and its alert is then unread
    /// again. Gives whether an ID was added, which counts as a change even
    /// when more IDs than the bound leave the set as it started; writing
    /// that same set again does no harm.
    pub fn insert_all(&mut self, place: &str, ids: &[String]) -> bool {
        let mut changed = false;
        for id in ids {
            changed |= self.insert(id, place);
        }
        changed
    }

    /// A new alert list of `place` is held, with the IDs of all its alerts,
    /// active or ended. The IDs of that place that the list no longer holds
    /// are dropped, since their alerts are over for good; each ID that the
    /// list holds now belongs to that place, so that only this place's next
    /// list can drop it. The IDs of other places stay, so that coming back
    /// to them finds their alerts still read. Gives whether the set changed.
    pub fn prune(&mut self, place: &str, ids: &[&str]) -> bool {
        let before = self.entries.clone();
        self.entries
            .retain(|entry| entry.place != place || ids.contains(&entry.id.as_str()));
        for entry in &mut self.entries {
            if ids.contains(&entry.id.as_str()) {
                entry.place = place.to_owned();
            }
        }
        self.entries != before
    }

    /// The entries that the file holds: those whose ID and place fit the
    /// bounds that a reading of the file accepts.
    fn file_entries(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|entry| fits(&entry.id, MAX_ID_BYTES) && fits(&entry.place, MAX_PLACE_BYTES))
            .collect()
    }
}

/// Something that the read alerts follow, as the applet sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The read of the file at start answered with this set. It is empty
    /// with no cache folder, with no file, with a file that cannot be
    /// used, and when the thread of the read failed.
    ReadAtStart(Viewed),
    /// The popup opened, whichever way. `ids` are the active alerts of the
    /// current place's list, in the order the popup shows them, and none
    /// with no list; `place` is that list's place.
    PopupOpened { place: String, ids: Vec<String> },
    /// A new alert list of the current place is held. `ids` are all its
    /// alerts, active or ended; `shown` are its active ones in the order
    /// the popup shows them when the popup is open, since the user then
    /// sees them arrive, and none when it is closed.
    ListHeld {
        place: String,
        ids: Vec<String>,
        shown: Option<Vec<String>>,
    },
    /// The full statement of an active alert of the current place's list
    /// was opened.
    StatementOpened { id: String, place: String },
    /// Every setting went back to its default, as on a new install.
    Restore,
}

/// What a change of the read alerts asks of the store, with the number of
/// the change: the set to write, or the removal of the file after a
/// restore. The numbers keep an older set from landing after a newer one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Write(u64, Viewed),
    Remove(u64),
}

/// The read alerts as the applet holds them, and whether the file has
/// been read yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The read at start has not answered. `kept` are the events since the
    /// start, in their order, which are made to the set of the file once it
    /// comes, so that none is lost; nothing is written before then, since
    /// a set made from nothing would replace the file unread. `set` is what
    /// those events make of an empty set, and it counts as read meanwhile.
    NotRead { kept: Vec<Event>, set: Viewed },
    /// The file has been read. `set` is the read alerts and `change` the
    /// number of its last change: 0 for the set as the file holds it.
    Read { set: Viewed, change: u64 },
}

impl Default for State {
    fn default() -> State {
        State::NotRead {
            kept: Vec::new(),
            set: Viewed::default(),
        }
    }
}

impl State {
    /// The alerts that count as read now.
    pub fn set(&self) -> &Viewed {
        match self {
            State::NotRead { set, .. } | State::Read { set, .. } => set,
        }
    }

    /// The number of the last change once the file has been read, so that
    /// a test can tell which changes were counted.
    #[cfg(test)]
    pub fn change(&self) -> Option<u64> {
        match self {
            State::NotRead { .. } => None,
            State::Read { change, .. } => Some(*change),
        }
    }

    /// Follows `event`, and gives the write or the removal that it asks
    /// of the store, if any. Each change of the set is written, with a
    /// number above every earlier one; a read that comes after the first
    /// one changes nothing, since the set it would replace holds the
    /// changes made since.
    pub fn step(self, event: Event) -> (State, Option<Effect>) {
        match (self, event) {
            // The restore empties the set that the kept events made, and
            // its removal is the first change, so that no write of before
            // it can land after it.
            (State::NotRead { .. }, Event::Restore) => (
                State::Read {
                    set: Viewed::default(),
                    change: 1,
                },
                Some(Effect::Remove(1)),
            ),
            (State::NotRead { kept, .. }, Event::ReadAtStart(file)) => {
                let mut set = file.clone();
                for event in &kept {
                    apply(&mut set, event);
                }
                if set == file {
                    (State::Read { set, change: 0 }, None)
                } else {
                    let effect = Effect::Write(1, set.clone());
                    (State::Read { set, change: 1 }, Some(effect))
                }
            }
            (State::NotRead { mut kept, mut set }, event) => {
                apply(&mut set, &event);
                kept.push(event);
                (State::NotRead { kept, set }, None)
            }
            (read @ State::Read { .. }, Event::ReadAtStart(_)) => (read, None),
            // The file goes even when the set is empty already, as on a
            // new install, rather than holding an empty set.
            (State::Read { change, .. }, Event::Restore) => (
                State::Read {
                    set: Viewed::default(),
                    change: change + 1,
                },
                Some(Effect::Remove(change + 1)),
            ),
            (State::Read { mut set, change }, event) => {
                if apply(&mut set, &event) {
                    let effect = Effect::Write(change + 1, set.clone());
                    let next = State::Read {
                        set,
                        change: change + 1,
                    };
                    (next, Some(effect))
                } else {
                    (State::Read { set, change }, None)
                }
            }
        }
    }
}

/// Makes to `set` the change that `event` asks for, and gives whether the
/// set changed. A list drops the IDs of its place that it no longer holds
/// before it adds the alerts that the open popup shows, and the two are one
/// change. The read at start and the restore are not made here, since they
/// replace the set.
fn apply(set: &mut Viewed, event: &Event) -> bool {
    match event {
        Event::PopupOpened { place, ids } => set.insert_all(place, ids),
        Event::ListHeld { place, ids, shown } => {
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let pruned = set.prune(place, &ids);
            let added = shown
                .as_ref()
                .is_some_and(|shown| set.insert_all(place, shown));
            pruned || added
        }
        Event::StatementOpened { id, place } => set.insert(id, place),
        Event::ReadAtStart(_) | Event::Restore => false,
    }
}

/// Whether a text has 1 to `max` bytes.
fn fits(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.len())
}

/// The file as it is written, with its fields in this order.
#[derive(Serialize)]
struct File<'a> {
    format: &'a str,
    version: u64,
    viewed: Vec<&'a Entry>,
}

/// Reads the file in `folder` at start. A missing file gives an empty set
/// with no log line, since that is how every first start looks. A file that
/// cannot be used gives an empty set and one log line that says why; it is
/// left as it is, and the next change of the set replaces it.
pub fn read(folder: &Path) -> Viewed {
    match read_file(&folder.join(FILE_NAME)) {
        Ok(viewed) => viewed,
        Err(Problem::Missing) => Viewed::default(),
        Err(Problem::Refused(why)) => {
            crate::log(&format!("viewed alerts: {why}; not used"));
            Viewed::default()
        }
    }
}

/// The read alerts at start: those of the store's file, or an empty set
/// with no log line when there is no cache folder and so no store. Then no
/// file is read at all, since any other folder could hold a file that is
/// not the account's.
pub fn read_at_start(store: Option<&Store>) -> Viewed {
    store.map_or_else(Viewed::default, |s| read(s.folder()))
}

enum Problem {
    Missing,
    Refused(String),
}

fn refused(why: &str) -> Problem {
    Problem::Refused(why.to_owned())
}

fn read_file(path: &Path) -> Result<Viewed, Problem> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Problem::Missing),
        Err(e) => return Err(Problem::Refused(format!("cannot be read ({e})"))),
    };
    // A link is not followed, so that the file cannot be made to stand for
    // some other file of the account.
    if !metadata.file_type().is_file() {
        return Err(refused("not a plain file"));
    }
    let mut bytes = Vec::new();
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| Problem::Refused(format!("cannot be read ({e})")))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(refused(&format!(
            "larger than {} KiB",
            MAX_FILE_BYTES / 1024
        )));
    }
    // The text is checked strictly: an ID with a broken byte replaced would
    // be another ID, and match no alert.
    let text = std::str::from_utf8(&bytes).map_err(|_| refused("not UTF-8"))?;
    let value: Value = serde_json::from_str(text).map_err(|_| refused("not JSON"))?;
    let Value::Object(fields) = value else {
        return Err(refused("not a JSON object"));
    };
    if fields.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(refused("not a store of viewed alerts"));
    }
    // The number 1 only: neither the text "1", nor true, nor 1.0.
    match fields.get("version") {
        Some(Value::Number(n)) if n.as_u64() == Some(VERSION) => {}
        _ => return Err(refused("another version")),
    }
    let Some(Value::Array(items)) = fields.get("viewed") else {
        return Err(refused("no list of viewed alerts"));
    };
    if items.len() > MAX_IDS {
        return Err(refused(&format!("more than {MAX_IDS} alerts")));
    }
    let mut viewed = Viewed::default();
    for item in items {
        let Value::Object(item) = item else {
            return Err(refused("an alert that is not an object"));
        };
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| fits(id, MAX_ID_BYTES))
            .ok_or_else(|| refused(&format!("an alert with no id of 1 to {MAX_ID_BYTES} bytes")))?;
        let place = item
            .get("place")
            .and_then(Value::as_str)
            .filter(|place| fits(place, MAX_PLACE_BYTES))
            .ok_or_else(|| {
                refused(&format!(
                    "an alert with no place of 1 to {MAX_PLACE_BYTES} bytes"
                ))
            })?;
        // An ID that is in the list twice keeps its first place.
        viewed.insert(id, place);
    }
    Ok(viewed)
}

/// Writes the whole set to the file in `folder`, as a cache file is
/// written: to a new file in the same folder, then renamed over the old
/// one, so that a crash leaves the old set or the new one, never half of
/// one. The file is for the user only, since it tells where the user is.
pub fn write(folder: &Path, viewed: &Viewed) -> io::Result<()> {
    let file = File {
        format: FORMAT,
        version: VERSION,
        viewed: viewed.file_entries(),
    };
    let mut text = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
    text.push('\n');
    crate::disk_cache::write_own_file(folder, FILE_NAME, &text)
}

/// Writes the set as `write` does, only when the name of the file holds
/// nothing or a plain file, and says why it did not write otherwise. The
/// name is judged before any new file is made, as the name of a cache file
/// is. A folder, a named pipe, a socket or a symbolic link of that name
/// was not made by the applet: a write would replace a pipe or a socket of
/// the user, leave its new file behind at each change beside a folder, or
/// replace a link that the read at start never follows.
fn write_if_ours(folder: &Path, viewed: &Viewed) -> Result<(), String> {
    let path = folder.join(FILE_NAME);
    match crate::disk_cache::holds_plain_file_or_nothing(&path) {
        Ok(true) => write(folder, viewed).map_err(|e| e.to_string()),
        Ok(false) => Err(format!("{FILE_NAME} is not a plain file")),
        Err(e) => Err(e.to_string()),
    }
}

/// The highest number of a change of the read alerts whose write or
/// removal was tried: one that wrote the file, a removal, and also a write
/// that failed or was refused. It is 0 before any, at each start of the
/// applet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Done(pub u64);

impl Done {
    /// Makes the write or the removal `effect` in `folder` when its change
    /// is later than every one tried before, and gives the next state. An
    /// older change does nothing, so that its set never lands over a newer
    /// one.
    ///
    /// A write that fails gives one log line and still moves the number:
    /// otherwise an older write that waited for its turn could land after
    /// it, and an alert read since would blink again after a restart. The
    /// set stays in memory, and the next change writes it again. A removal
    /// counts as made even when it fails, with one log line, so that a
    /// write of the set from before the restore, which may still be
    /// waiting, never puts the old ids back on the disk.
    pub fn step(self, folder: &Path, effect: &Effect) -> Done {
        match effect {
            Effect::Write(number, viewed) if *number > self.0 => {
                if let Err(why) = write_if_ours(folder, viewed) {
                    crate::log(&format!("viewed alerts: not written ({why})"));
                }
                Done(*number)
            }
            Effect::Remove(number) if *number > self.0 => {
                if let Err(e) = crate::disk_cache::remove_own_file(&folder.join(FILE_NAME)) {
                    crate::log(&format!("viewed alerts: not removed ({e})"));
                }
                Done(*number)
            }
            Effect::Write(..) | Effect::Remove(_) => self,
        }
    }
}

/// Where the set is written, and which of its changes reached the disk.
/// Each write and removal runs on a thread of its own, off the applet's
/// update, so two of them may wait at once or end in any order. They take
/// their turns under one lock, which holds the state that `Done::step`
/// changes: one write or removal at a time, each from the state the one
/// before it left.
#[derive(Clone, Debug)]
pub struct Store {
    folder: PathBuf,
    done: Arc<Mutex<Done>>,
}

impl Store {
    pub fn new(folder: PathBuf) -> Store {
        Store {
            folder,
            done: Arc::new(Mutex::new(Done::default())),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The number of the last change that reached the disk, which only the
    /// tests need to see.
    #[cfg(test)]
    pub fn done(&self) -> Done {
        *self.done.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes the write or the removal that a change of the read alerts
    /// asked for. The lock is held from the check of the number to the
    /// end of the rename or the removal, so that two of them never run at
    /// once and end in another order than their numbers.
    pub fn hand(&self, effect: &Effect) {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        *done = done.step(&self.folder, effect);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testing::v02::read_tsv;
    use crate::testing::{mode, names_in, overlay, scratch};

    /// The entries `[id, place]` as the expected tables write them.
    pub(crate) fn entries_of(value: &Value) -> Vec<Entry> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| Entry {
                id: pair[0].as_str().unwrap().to_owned(),
                place: pair[1].as_str().unwrap().to_owned(),
            })
            .collect()
    }

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    /// A cache folder of its own for one test, holding `bytes` as the file.
    fn folder_with(name: &str, bytes: &[u8]) -> PathBuf {
        let folder = scratch(name);
        fs::write(folder.join(FILE_NAME), bytes).unwrap();
        folder
    }

    // Each store file of the expected table, put in a cache folder as the
    // file, is used with exactly its entries, in order and with an ID that
    // is there twice kept once, or is refused with an empty set and one log
    // line. A refused file stays as it was.
    #[test]
    fn each_store_file_is_used_with_its_entries_or_refused() {
        let rows = read_tsv("expected/viewed/reads.tsv");
        assert_eq!(rows.len(), 22);
        let mut outcomes = std::collections::BTreeMap::new();
        for row in &rows {
            let name = &row["file"];
            let bytes = fs::read(overlay(&format!("expected/viewed/{name}"))).unwrap();
            let folder = folder_with("viewed-read", &bytes);
            crate::take_logged();
            let viewed = read(&folder);
            let logged = crate::take_logged();
            match row["outcome"].as_str() {
                "used" => {
                    assert_eq!(
                        viewed.entries(),
                        entries_of(&json(&row["viewed"])),
                        "{name}"
                    );
                    assert!(logged.is_empty(), "{name}: {logged:?}");
                }
                "refused" => {
                    assert_eq!(viewed, Viewed::default(), "{name}");
                    assert_eq!(logged.len(), 1, "{name}: {logged:?}");
                    assert!(logged[0].starts_with("viewed alerts: "), "{name}");
                    assert_eq!(fs::read(folder.join(FILE_NAME)).unwrap(), bytes, "{name}");
                }
                other => panic!("{name}: outcome {other}"),
            }
            *outcomes.entry(row["outcome"].clone()).or_insert(0) += 1;
        }
        assert_eq!(outcomes["used"], 5);
        assert_eq!(outcomes["refused"], 17);
    }

    // With no cache folder there is no store, and the start gives an empty
    // set with nothing in the log. With a store whose folder holds a good
    // file, the start gives that file's entries.
    #[test]
    fn a_start_with_no_cache_folder_reads_no_file() {
        crate::take_logged();
        assert_eq!(read_at_start(None), Viewed::default());
        assert!(crate::take_logged().is_empty());

        let good = fs::read(overlay("expected/viewed/good.json")).unwrap();
        let folder = folder_with("viewed-at-start", &good);
        let started = read_at_start(Some(&Store::new(folder.clone())));
        assert!(!started.entries().is_empty());
        assert_eq!(started, read(&folder));
        assert!(crate::take_logged().is_empty());
    }

    // A file that is well formed but for one byte 0xFF inside an ID is not
    // UTF-8, and is refused with one log line rather than read with the
    // byte replaced, which would make an ID of no alert.
    #[test]
    fn a_file_that_is_not_utf8_is_refused() {
        let good = fs::read(overlay("expected/viewed/good.json")).unwrap();
        let text = String::from_utf8(good).unwrap();
        let at = text.find("sundog001").unwrap();
        let mut bytes = text.into_bytes();
        bytes[at] = 0xFF;
        let folder = folder_with("viewed-not-utf8", &bytes);
        crate::take_logged();
        assert_eq!(read(&folder), Viewed::default());
        assert_eq!(crate::take_logged(), ["viewed alerts: not UTF-8; not used"]);
    }

    // With no file there is an empty set and nothing in the log. A folder
    // of the file's name, and a link of that name to a good store file,
    // are not read, each with one log line, and are left in place.
    #[test]
    fn a_missing_file_a_folder_and_a_link_give_an_empty_set() {
        let folder = scratch("viewed-missing");
        crate::take_logged();
        assert_eq!(read(&folder), Viewed::default());
        assert!(crate::take_logged().is_empty());

        fs::create_dir(folder.join(FILE_NAME)).unwrap();
        assert_eq!(read(&folder), Viewed::default());
        assert_eq!(
            crate::take_logged(),
            ["viewed alerts: not a plain file; not used"]
        );
        assert!(folder.join(FILE_NAME).is_dir());

        let linked = scratch("viewed-link");
        std::os::unix::fs::symlink(overlay("expected/viewed/good.json"), linked.join(FILE_NAME))
            .unwrap();
        assert_eq!(read(&linked), Viewed::default());
        assert_eq!(crate::take_logged().len(), 1);
        assert!(
            fs::symlink_metadata(linked.join(FILE_NAME))
                .unwrap()
                .is_symlink()
        );
    }

    /// The set that each sequence of the expected table starts from. The
    /// table gives the set after each step; these are the sets before the
    /// first, which its first step shows: none for most, the 100 IDs
    /// `sundog001` to `sundog100` at Denver for the bound, and one ID at
    /// Denver where the first step drops or keeps one.
    fn start_set(case: &str) -> Viewed {
        let denver = "39.74,-104.99";
        let mut start = Viewed::default();
        match case {
            "open-update-replace" | "other-place" => {}
            "bound" => {
                for n in 1..=100 {
                    start.insert(
                        &format!("urn:oid:2.49.0.1.840.0.sundog{n:03}.001.1"),
                        denver,
                    );
                }
            }
            "list-empty" | "long-id" => {
                start.insert("urn:oid:2.49.0.1.840.0.sundog001.001.1", denver);
            }
            other => panic!("no start set for {other}"),
        }
        start
    }

    // Each sequence of the expected table, from its start set: after each
    // step the set holds the expected entries, the file is written exactly
    // when the step changed the set, and a file written then reads back to
    // the expected entries, with mode 0600 in a folder of mode 0700, with no
    // partial file left behind. Among them, a list of another place keeps
    // the ID of the first, and an ID longer than the file allows stays in
    // memory only.
    #[test]
    fn each_sequence_gives_its_sets_and_its_writes() {
        let rows = read_tsv("expected/viewed/steps.tsv");
        assert_eq!(rows.len(), 16);
        let mut cases = std::collections::BTreeSet::new();
        let mut viewed = Viewed::default();
        let mut store = None;
        let mut number = 0;
        for row in &rows {
            let case = &row["case"];
            if cases.insert(case.clone()) {
                viewed = start_set(case);
                store = Some(Store::new(scratch("viewed-steps").join("cache")));
            }
            let store = store.as_ref().unwrap();
            let file = store.folder().join(FILE_NAME);
            let before = fs::read(&file).ok();
            let argument = json(&row["argument"]);
            let place = &row["place"];
            let changed = match row["event"].as_str() {
                "open" => viewed.insert(argument.as_str().unwrap(), place),
                "list" => {
                    let ids: Vec<&str> = argument
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|id| id.as_str().unwrap())
                        .collect();
                    viewed.prune(place, &ids)
                }
                other => panic!("{case}: event {other}"),
            };
            if changed {
                number += 1;
                store.hand(&Effect::Write(number, viewed.clone()));
            }
            let step = format!("{case} {}", row["step"]);
            assert_eq!(
                viewed.entries(),
                entries_of(&json(&row["viewed"])),
                "{step}"
            );
            assert_eq!(changed, row["written"] == "yes", "{step}");
            if changed {
                assert_eq!(
                    read(store.folder()).entries(),
                    entries_of(&json(&row["file_viewed"])),
                    "{step}"
                );
                assert_eq!(mode(&file), 0o600, "{step}");
                assert_eq!(mode(store.folder()), 0o700, "{step}");
                assert_eq!(names_in(store.folder()), [FILE_NAME], "{step}");
            } else {
                assert_eq!(fs::read(&file).ok(), before, "{step}");
                assert!(row["file_viewed"] == "null", "{step}");
            }
        }
        assert_eq!(cases.len(), 5);
    }

    // The file goes in by a rename: a file of the store name that is
    // already there, open for reading, keeps its old bytes, and the name
    // then holds a new file.
    #[test]
    fn a_write_replaces_the_file_by_a_rename() {
        let folder = scratch("viewed-rename");
        let mut viewed = Viewed::default();
        viewed.insert("one", "39.74,-104.99");
        write(&folder, &viewed).unwrap();
        let mut old = fs::File::open(folder.join(FILE_NAME)).unwrap();
        let old_bytes = fs::read(folder.join(FILE_NAME)).unwrap();
        viewed.insert("two", "39.74,-104.99");
        write(&folder, &viewed).unwrap();
        let mut kept = Vec::new();
        old.read_to_end(&mut kept).unwrap();
        assert_eq!(kept, old_bytes);
        assert_eq!(read(&folder), viewed);
    }

    // A write that cannot be made, because a plain file stands where the
    // folder should be, gives one log line and still counts as tried, so
    // the store's number moves to it. The next change, once the folder can
    // be made, writes again, and a write of an older change after it is
    // not made.
    #[test]
    fn a_failed_write_counts_as_tried_and_the_next_change_writes_again() {
        let root = scratch("viewed-fails");
        let folder = root.join("cache");
        fs::write(&folder, "not a folder").unwrap();
        let store = Store::new(folder.clone());
        let mut viewed = Viewed::default();
        viewed.insert("one", "39.74,-104.99");
        crate::take_logged();
        store.hand(&Effect::Write(1, viewed.clone()));
        let logged = crate::take_logged();
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert!(logged[0].starts_with("viewed alerts: not written"));
        assert_eq!(store.done(), Done(1));

        fs::remove_file(&folder).unwrap();
        viewed.insert("two", "39.74,-104.99");
        store.hand(&Effect::Write(2, viewed.clone()));
        assert_eq!(read(&folder), viewed);
        let mut older = Viewed::default();
        older.insert("one", "39.74,-104.99");
        store.hand(&Effect::Write(1, older));
        assert_eq!(read(&folder), viewed);
        assert!(crate::take_logged().is_empty());
    }

    // The removal of the file, when the settings go back to their defaults,
    // takes away a plain file, and a link but not the file it points to,
    // with no log line. A named pipe of that name was not made by the
    // applet: it stays, with one log line. A missing file gives none.
    #[test]
    fn a_removal_takes_a_file_or_a_link_and_leaves_a_pipe() {
        use std::os::unix::fs::FileTypeExt;
        let root = scratch("viewed-remove");
        let folder = root.join("cache");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(FILE_NAME);
        let store = Store::new(folder.clone());
        crate::take_logged();

        fs::write(&path, "{}").unwrap();
        store.hand(&Effect::Remove(1));
        assert!(fs::symlink_metadata(&path).is_err());
        let target = root.join("outside.json");
        fs::write(&target, "{}").unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        store.hand(&Effect::Remove(2));
        assert!(fs::symlink_metadata(&path).is_err());
        assert!(target.exists());
        assert_eq!(crate::take_logged(), Vec::<String>::new());

        crate::testing::make_fifo(&path);
        store.hand(&Effect::Remove(3));
        let logged = crate::take_logged();
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert!(
            logged[0].starts_with("viewed alerts: not removed"),
            "{logged:?}"
        );
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_fifo());

        fs::remove_file(&path).unwrap();
        store.hand(&Effect::Remove(4));
        assert_eq!(crate::take_logged(), Vec::<String>::new());
    }

    // Past 100 IDs the oldest goes, and an ID already in the set is not
    // added again and keeps its place in the order.
    #[test]
    fn the_set_keeps_the_latest_hundred_ids() {
        let mut viewed = Viewed::default();
        for n in 0..=MAX_IDS {
            assert!(viewed.insert(&format!("id-{n}"), "a"));
        }
        assert_eq!(viewed.entries().len(), MAX_IDS);
        assert_eq!(viewed.entries()[0].id, "id-1");
        assert!(!viewed.insert("id-5", "b"));
        assert_eq!(viewed.entries()[4].place, "a");
    }
}
