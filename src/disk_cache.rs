//! The copy of the cache on disk, so that the panel has data at once after
//! a restart, before any request.
//!
//! The folder holds one file per kind of answer, `<provider>-<kind>.json`,
//! with the last answer of that kind that the provider marked for the disk.
//! A file is a JSON object with a format mark, a version, the place it
//! belongs to and the answer's body as it arrived. At start, a file is used
//! only when every one of those still fits; any other file is removed,
//! except the store of the alerts the user has read (`crate::viewed`). The
//! disk is never needed for a round: a file that cannot be written gives
//! one log line, and the applet goes on from memory.
//!
//! Every read, write and removal of the folder goes through one function,
//! `DiskCache::step`, which runs while it holds the one queue of the folder
//! and judges each name it touches with one function, `DiskCache::classify`.
//! So the changes of the applet are made one at a time in the order they
//! were asked, and no read or removal treats an entry differently from
//! another.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use serde::Serialize;
use serde_json::Value;

use crate::cache::{Cached, DiskChange, Event, MAX_AHEAD_SECONDS, MemoryCache};
use crate::provider::{
    AlertList, AlertProvider, Forecast, Place, Provider, ProviderError, fetch, fetch_alerts,
};
use crate::refresh::Abandon;
use crate::time::{Time, parse_iso};

/// The format mark of a cache file, which tells it apart from any other
/// JSON file.
const FORMAT: &str = "sundog-cache";

/// The version of the file layout. A file of another version is not read.
const VERSION: u64 = 1;

/// The HTTP status that every file names. Only answers of status 200 are
/// kept, so the answer itself holds no status; the file keeps the field,
/// and a file that names another status is not used.
const STATUS: u16 = 200;

/// A file older than this is not used: a forecast of a week ago tells
/// nothing about today.
const MAX_AGE_SECONDS: i64 = 7 * 86400;

/// The largest cache file that is read. A kept body has at most 16 MiB,
/// which the file holds as a JSON string of at most twice that size, and
/// the other fields take a few hundred bytes; 40 MiB holds every file that
/// the applet writes, with room to spare. Without a bound, a large file
/// that something else put in the folder would be read whole into memory
/// at every start.
const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;

/// Why a file over `MAX_FILE_BYTES` is not used.
fn too_large() -> String {
    format!("larger than {MAX_FILE_BYTES} bytes")
}

/// The whole content of a cache file, taking at most one byte more than
/// `MAX_FILE_BYTES` from it, so that a file that grows after its size was
/// checked is refused as a larger one is, and never read whole.
fn read_bounded(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot be read ({e})"))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

/// The names of a listing of the cache folder, in the order of the listing.
/// An entry that the listing gives as an error, such as an I/O error in
/// the middle of it, is skipped and the listing goes on. The first such
/// error gives one log line, which explains why the panel then shows no
/// data until the first round; the later ones give none, so that a folder
/// that fails at every entry writes one line and not one for each.
fn listed_names(listing: impl IntoIterator<Item = io::Result<OsString>>) -> Vec<OsString> {
    let mut told = false;
    let mut names = Vec::new();
    for entry in listing {
        match entry {
            Ok(name) => names.push(name),
            Err(e) if !told => {
                told = true;
                let detail = log_detail(&e.to_string());
                crate::log(&format!("cache folder: an entry cannot be read ({detail})"));
            }
            Err(_) => {}
        }
    }
    names
}

/// The text of an error as one log line can hold it: control characters,
/// line breaks among them, become spaces; each run of characters without
/// white space that holds `://` or `@` becomes `<url>`, since an error can
/// name an address with a user name and a password; the text is cut to its
/// first 200 characters; and an empty text is `unknown`.
fn log_detail(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut shown = String::new();
    for piece in flat.split_inclusive(char::is_whitespace) {
        let run = piece.trim_end_matches(char::is_whitespace);
        if run.contains("://") || run.contains('@') {
            shown.push_str("<url>");
        } else {
            shown.push_str(run);
        }
        shown.push_str(&piece[run.len()..]);
    }
    let cut: String = shown.chars().take(200).collect();
    if cut.is_empty() {
        "unknown".to_owned()
    } else {
        cut
    }
}

/// The cache folder of the account, from the environment of the process.
/// Inside the Flatpak, `XDG_CACHE_HOME` is the app's own folder.
pub fn account_folder() -> Option<PathBuf> {
    cache_folder(
        std::env::var_os("XDG_CACHE_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

/// The cache folder for the values of `XDG_CACHE_HOME` and `HOME`:
/// `$XDG_CACHE_HOME/<app ID>/`, else `$HOME/.cache/<app ID>/`, else none.
/// A value that is not an absolute path counts as unset. For
/// `XDG_CACHE_HOME` the base directory rules ask for that; for `HOME`, an
/// empty or relative value would otherwise put the files under whatever
/// folder the process was started in.
pub fn cache_folder(xdg_cache_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let absolute = |value: Option<&OsStr>| value.map(PathBuf::from).filter(|p| p.is_absolute());
    let base = absolute(xdg_cache_home).or_else(|| Some(absolute(home)?.join(".cache")))?;
    Some(base.join(crate::applet::APP_ID))
}

/// What an entry of the cache folder is by its type alone, looked at
/// without following a link. Both the judgement of a cache file and the
/// removal of the store of the read alerts start from it, so that the two
/// agree on which entries the applet may take.
#[derive(Clone, Copy, Debug, PartialEq)]
enum EntryType {
    /// No entry of that name.
    Missing,
    /// A plain file, the only kind of entry that the applet writes.
    Plain,
    /// A symbolic link. Removing or replacing it changes only the link,
    /// never the file it points to, so the applet may do either.
    Link,
    /// Any other entry, such as a folder, a named pipe or a socket. The
    /// applet did not make it and never reads, writes over or removes it.
    NotMade,
}

/// The type of the entry at `path`; an error other than a missing entry
/// is the caller's to report.
fn entry_type(path: &Path) -> io::Result<EntryType> {
    let kind = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata.file_type(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(EntryType::Missing),
        Err(e) => return Err(e),
    };
    Ok(if kind.is_symlink() {
        EntryType::Link
    } else if kind.is_file() {
        EntryType::Plain
    } else {
        EntryType::NotMade
    })
}

/// Removes one of the applet's files from the cache folder. A plain file
/// goes, and so does a symbolic link, the link itself and never the file
/// it points to. An entry that the applet did not make stays, and the
/// removal fails with an error that the caller logs. A name with no entry
/// counts as removed.
pub fn remove_own_file(path: &Path) -> io::Result<()> {
    match entry_type(path)? {
        EntryType::Missing => Ok(()),
        EntryType::NotMade => Err(not_ours()),
        EntryType::Plain | EntryType::Link => match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    }
}

/// Whether the name at `path` holds a plain file or no entry at all,
/// judged without following a link, as every name of the cache folder is
/// judged. The store of the read alerts writes only there, and refuses a
/// link too, since its read at start never follows one.
pub fn holds_plain_file_or_nothing(path: &Path) -> io::Result<bool> {
    Ok(matches!(
        entry_type(path)?,
        EntryType::Missing | EntryType::Plain
    ))
}

/// The error of a change of a name whose entry the applet did not make.
fn not_ours() -> io::Error {
    io::Error::other("not a plain file, left in place")
}

/// One cache file, with its fields in the order in which they are written.
#[derive(Serialize)]
struct File<'a> {
    format: &'a str,
    version: u64,
    provider: &'a str,
    kind: &'a str,
    place: &'a str,
    url: &'a str,
    status: u16,
    fetched_at: String,
    fresh_until: String,
    body: &'a str,
}

/// The cache files of one provider in one folder.
#[derive(Clone, Debug)]
pub struct DiskCache {
    folder: PathBuf,
    provider: String,
    /// The one queue of the folder, shared by the files of every provider
    /// in it. Each step of the folder holds it for its whole run, so that
    /// the changes are made one at a time in the order they were asked: a
    /// removal comes after the writes asked before it, and a job's flag,
    /// read under it, is read only after every earlier change has ended.
    queue: Arc<Mutex<()>>,
    /// The flag of the job that reads the files at start, when this copy
    /// is that job's. A read whose job was abandoned, because the place
    /// changed while it ran, removes nothing, since the round of the new
    /// place may already have written its files.
    job: Option<Abandon>,
}

/// The queue of `folder`, the same for every copy of the cache of every
/// provider that keeps its files there. A queue for each provider would
/// let the removals of one provider's files run between the decision of
/// another provider's job to write and its write. The queue is found by
/// the path exactly as it is given, so two spellings of one folder would
/// get two queues; the applet makes every `DiskCache` from the one path
/// that `account_folder()` gives, so its folder has one queue.
fn queue_of(folder: &Path) -> Arc<Mutex<()>> {
    static QUEUES: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
        LazyLock::new(Default::default);
    let mut queues = QUEUES.lock().unwrap_or_else(|e| e.into_inner());
    queues.entry(folder.to_owned()).or_default().clone()
}

/// What a read at start judges a plain file by: the place the file must
/// belong to, the time its age is counted to, and the provider's check
/// that a body reads as an answer of its kind.
#[derive(Clone, Copy)]
pub struct Judge<'a> {
    pub place: &'a str,
    pub now: Time,
    pub reads_as: &'a dyn Fn(&str, &[u8]) -> bool,
}

/// What one name of the cache folder holds on the disk. There is no start
/// state: the state is whatever the disk holds, nothing on a new install.
#[derive(Clone, Debug, PartialEq)]
pub enum FileState {
    /// No entry of that name.
    Missing,
    /// A plain file, not judged: a change of a job replaces or removes it
    /// whatever it holds.
    Plain,
    /// A plain file that passes every check for the place and now, with
    /// the answer it gives.
    Usable(Box<Cached>),
    /// A plain file that fails a check, with the first one it fails: a
    /// broken or old file, one of another place or provider, one not named
    /// for a kind, and the new file that an interrupted write left.
    Unusable(String),
    /// A symbolic link. A read never follows it, also when it points to a
    /// usable file, so that a link put in the folder cannot decide what
    /// the view shows; a write replaces the link itself, and a removal
    /// takes the link and never the file it points to.
    Link,
    /// An entry the applet did not make, a folder, a named pipe or a
    /// socket, and the store of the read alerts, which shares the folder.
    /// It is neither read, written over nor removed.
    NotOurs,
}

/// What asks the folder for a step.
pub enum FileEvent<'a> {
    /// The end of a job's requests: the changes that the memory cache owed
    /// the disk, for the place it was bound to.
    Changes {
        place: &'a str,
        changes: &'a [DiskChange],
    },
    /// The read of the whole folder at start. The names in `left` belong
    /// to another provider of the place, which reads them itself.
    ReadFolder {
        judge: Judge<'a>,
        left: &'a [String],
    },
    /// The read at start of the file of one kind alone.
    ReadKind { judge: Judge<'a>, kind: &'a str },
    /// The removal of the files of some kinds: from Restore Defaults, or
    /// from a read at start that finds that the place has no provider.
    RemoveKinds { kinds: &'a [&'a str] },
}

/// What a step of the folder gives back.
#[derive(Debug, PartialEq)]
pub struct FileOutcome {
    /// The answers of the usable files that a read found.
    pub answers: Vec<Cached>,
    /// Whether every write and removal that the step tried was made.
    pub all_made: bool,
}

/// Gives one log line for a change of the file `name` that was not made,
/// and whether it was made.
fn logged(name: &str, result: io::Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(e) => {
            crate::log(&format!("cache file {name}: not changed ({e})"));
            false
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Set by a test to make the rename of a written file fail on this
    /// thread, after the new file is complete.
    static RENAME_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Renames the complete new file over the name of its kind.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(test)]
    if RENAME_FAILS.get() {
        return Err(io::Error::other("rename refused by the test"));
    }
    fs::rename(from, to)
}

/// Writes `text` as the file `name` in `folder`, the way both the cache
/// files and the store of the read alerts are written: first to a new
/// file in the same folder, then renamed over the old one, so that a crash
/// at any moment leaves either the old file or the new one, never half of
/// one. The folder is made for the user only and the file is readable by
/// the user only, since both files show where the user is. A new file
/// that a failed step leaves behind is removed.
pub fn write_own_file(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    // The process ID keeps two applets, one in each of two panels, from
    // writing the same new file at once.
    let partial = folder.join(format!(".{name}.{}.partial", std::process::id()));
    let written = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&partial)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| rename(&partial, &folder.join(name)));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

impl DiskCache {
    /// The files of `provider`, named by its identity text, in `folder`,
    /// which is made when the first file is written.
    pub fn new(folder: PathBuf, provider: &str) -> DiskCache {
        DiskCache {
            queue: queue_of(&folder),
            folder,
            provider: provider.to_owned(),
            job: None,
        }
    }

    /// This copy of the cache for the job whose flag is `job`: its reads
    /// at start, and the removals they make, read the flag under the queue.
    pub fn in_job(&self, job: &Abandon) -> DiskCache {
        DiskCache {
            job: Some(job.clone()),
            ..self.clone()
        }
    }

    fn job_flag(&self) -> Option<&AtomicBool> {
        self.job.as_ref().map(Abandon::flag)
    }

    /// Removes the file of each of `kinds`, after every change asked
    /// before. The folder and every other file in it stay; a file that
    /// cannot be removed gives one log line.
    pub fn remove_kinds(&self, kinds: &[&str]) {
        self.step(FileEvent::RemoveKinds { kinds }, self.job_flag());
    }

    /// The name of the file of one kind of answer of this provider.
    pub fn file_name(&self, kind: &str) -> String {
        format!("{}-{kind}.json", self.provider)
    }

    /// Holds the queue of the folder until the guard is dropped.
    fn hold(&self) -> MutexGuard<'_, ()> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Makes one step of the folder while it holds the queue: the changes
    /// of a job, a read at start, or a removal of kinds. `abandoned` is the
    /// flag of the job that asks, none for Restore Defaults. A change or a
    /// write that fails gives one log line and does not stop the others.
    pub fn step(&self, event: FileEvent<'_>, abandoned: Option<&AtomicBool>) -> FileOutcome {
        let _queue = self.hold();
        // Read only now: a job abandoned while its step waited for an
        // earlier one must change nothing.
        let abandoned = abandoned.is_some_and(|flag| flag.load(Ordering::SeqCst));
        let mut outcome = FileOutcome {
            answers: Vec::new(),
            all_made: true,
        };
        match event {
            FileEvent::Changes { place, changes } => {
                if abandoned {
                    return outcome;
                }
                for change in changes {
                    outcome.all_made &= match change {
                        DiskChange::Write(cached) => self.write_kind(place, cached),
                        DiskChange::Remove(kind) => self.remove_name(&self.file_name(kind)),
                    };
                }
            }
            FileEvent::ReadFolder { judge, left } => {
                for name in self.names() {
                    if !left.iter().any(|kept| OsStr::new(kept) == name) {
                        self.read_name(&name, &judge, abandoned, &mut outcome);
                    }
                }
            }
            FileEvent::ReadKind { judge, kind } => {
                let name = OsString::from(self.file_name(kind));
                self.read_name(&name, &judge, abandoned, &mut outcome);
            }
            FileEvent::RemoveKinds { kinds } => {
                if abandoned {
                    return outcome;
                }
                for kind in kinds {
                    outcome.all_made &= self.remove_name(&self.file_name(kind));
                }
            }
        }
        outcome
    }

    /// Says what the entry `name` of the folder is. With `judge`, a plain
    /// file is judged by every check of a read at start; without one, as
    /// for a change, it is only a plain file.
    pub fn classify(&self, name: &OsStr, judge: Option<&Judge<'_>>) -> FileState {
        let path = self.folder.join(name);
        match entry_type(&path) {
            Ok(EntryType::Plain) => {}
            Ok(EntryType::Missing) => return FileState::Missing,
            Ok(EntryType::Link) => return FileState::Link,
            Ok(EntryType::NotMade) => return FileState::NotOurs,
            Err(e) => return FileState::Unusable(format!("cannot be read ({e})")),
        }
        // The store of the read alerts has a name of the same form, but it
        // is no cache file and must survive every start.
        if name == crate::viewed::FILE_NAME {
            return FileState::NotOurs;
        }
        match judge {
            None => FileState::Plain,
            Some(judge) => match self.read(&path, &name.to_string_lossy(), judge) {
                Ok(cached) => FileState::Usable(Box::new(cached)),
                Err(why) => FileState::Unusable(why),
            },
        }
    }

    /// The names of the entries of the folder; none when there is no
    /// folder.
    fn names(&self) -> Vec<OsString> {
        match fs::read_dir(&self.folder) {
            Ok(entries) => listed_names(entries.map(|entry| entry.map(|e| e.file_name()))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                crate::log(&format!("cache folder: cannot be read ({e})"));
                Vec::new()
            }
        }
    }

    /// The read at start of one name: a usable file gives its answer, and
    /// an unusable one is removed with a log line, unless the read's job
    /// was abandoned; the next start then judges it again.
    fn read_name(
        &self,
        name: &OsStr,
        judge: &Judge<'_>,
        abandoned: bool,
        outcome: &mut FileOutcome,
    ) {
        match self.classify(name, Some(judge)) {
            FileState::Usable(cached) => outcome.answers.push(*cached),
            FileState::Unusable(why) if !abandoned => {
                let shown = name.to_string_lossy();
                crate::log(&format!("cache file {shown}: {why}; removed"));
                match fs::remove_file(self.folder.join(name)) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => {
                        crate::log(&format!("cache file {shown}: cannot be removed ({e})"));
                        outcome.all_made = false;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Writes the file of one answer, unless the name holds an entry the
    /// applet did not make.
    fn write_kind(&self, place: &str, cached: &Cached) -> bool {
        let name = self.file_name(&cached.kind);
        let result = match self.classify(OsStr::new(&name), None) {
            FileState::NotOurs => Err(not_ours()),
            _ => self.write(&name, place, cached),
        };
        logged(&name, result)
    }

    /// Removes the plain file or the link of one name, as
    /// `remove_own_file` does, except that the store of the read alerts is
    /// never taken as a cache file; a name with no entry counts as removed.
    fn remove_name(&self, name: &str) -> bool {
        let result = match self.classify(OsStr::new(name), None) {
            FileState::NotOurs => Err(not_ours()),
            _ => remove_own_file(&self.folder.join(name)),
        };
        logged(name, result)
    }

    /// Makes the changes of a job for `place` as the end of its requests
    /// does, for a job that nothing abandons.
    #[cfg(test)]
    pub fn apply(&self, place: &str, changes: &[DiskChange]) -> bool {
        self.step(FileEvent::Changes { place, changes }, None)
            .all_made
    }

    /// Writes the file of one answer with `write_own_file`, whole or not
    /// at all, and readable by the user only.
    fn write(&self, name: &str, place: &str, cached: &Cached) -> io::Result<()> {
        let body = std::str::from_utf8(&cached.body)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "body is not UTF-8"))?;
        let file = File {
            format: FORMAT,
            version: VERSION,
            provider: &self.provider,
            kind: &cached.kind,
            place,
            url: &cached.url,
            status: STATUS,
            fetched_at: cached.fetched_at.to_string(),
            fresh_until: cached.fresh_until.to_string(),
            body,
        };
        let mut text = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
        text.push('\n');
        write_own_file(&self.folder, name, &text)
    }

    /// Reads the files that are still usable for `place` at `now`, with the
    /// provider's check that each body reads as an answer of its kind.
    /// Every other file in the folder is removed, with one log line, so
    /// that a broken or outdated file is not read again at every start.
    #[cfg(test)]
    pub fn load(
        &self,
        place: &str,
        now: Time,
        reads_as: &dyn Fn(&str, &[u8]) -> bool,
    ) -> Vec<Cached> {
        let judge = Judge {
            place,
            now,
            reads_as,
        };
        let read = FileEvent::ReadFolder { judge, left: &[] };
        self.step(read, None).answers
    }

    /// Reads one plain file and says why it cannot be used, when it cannot.
    fn read(&self, path: &Path, name: &str, judge: &Judge<'_>) -> Result<Cached, String> {
        let Judge {
            place,
            now,
            reads_as,
        } = *judge;
        let unreadable = |e: io::Error| format!("cannot be read ({e})");
        let file = fs::File::open(path).map_err(unreadable)?;
        if file.metadata().map_err(unreadable)?.len() > MAX_FILE_BYTES {
            return Err(too_large());
        }
        let bytes = read_bounded(file)?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| "not JSON".to_owned())?;
        let text = |field: &str| {
            value
                .get(field)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("no text {field}"))
        };
        if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err("not a cache file".to_owned());
        }
        if value.get("version").and_then(Value::as_u64) != Some(VERSION) {
            return Err("another version".to_owned());
        }
        let provider = text("provider")?;
        let kind = text("kind")?;
        if provider != self.provider || name != format!("{provider}-{kind}.json") {
            return Err("provider or kind does not match the file name".to_owned());
        }
        if text("place")? != place {
            return Err("another place".to_owned());
        }
        if value.get("status").and_then(Value::as_u64) != Some(u64::from(STATUS)) {
            return Err("not a successful answer".to_owned());
        }
        let fetched_at = utc(text("fetched_at")?).ok_or("fetched_at does not read")?;
        let fresh_until = utc(text("fresh_until")?).ok_or("fresh_until does not read")?;
        if now.seconds_since(fetched_at) > MAX_AGE_SECONDS {
            return Err(format!("older than {} days", MAX_AGE_SECONDS / 86400));
        }
        if fetched_at.seconds_since(now) > MAX_AHEAD_SECONDS {
            return Err("fetched later than now".to_owned());
        }
        let body = text("body")?.as_bytes().to_vec();
        if !reads_as(kind, &body) {
            return Err("body does not read as its kind".to_owned());
        }
        Ok(Cached {
            url: text("url")?.to_owned(),
            kind: kind.to_owned(),
            body,
            fetched_at,
            fresh_until,
        })
    }
}

/// A time in the one form that the files are written in,
/// `YYYY-MM-DDTHH:MM:SSZ`, and in no other.
fn utc(text: &str) -> Option<Time> {
    let time = parse_iso(text)?.time;
    (time.to_string() == text).then_some(time)
}

/// The start of the applet for a place: the usable files go into the
/// memory cache, and the provider makes a model from them alone when they
/// are enough, so that the panel shows data before any request.
pub fn load_at_start(
    provider: &dyn Provider,
    disk: Option<&DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
) -> Option<Forecast> {
    load_keeping(provider, disk, place, now, cache, &[])
}

/// The start as `load_at_start` makes it, which leaves the files named in
/// `kept` for another provider of the same place to read.
pub fn load_keeping(
    provider: &dyn Provider,
    disk: Option<&DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    kept: &[String],
) -> Option<Forecast> {
    load_files(provider, disk, place, now, cache, |disk, judge| {
        let read = FileEvent::ReadFolder { judge, left: kept };
        disk.step(read, disk.job_flag())
    })?;
    provider.cached_model(place, now, cache)
}

/// A read at start of the folder of `disk`: `read` makes the step of the
/// folder with the judge for `place` at `now`, which checks each body with
/// `provider`, and each usable file it finds goes into the memory cache.
/// The place is named first, since a cache bound to no place keeps
/// nothing. Gives nothing when there is no cache folder.
fn load_files(
    provider: &dyn Provider,
    disk: Option<&DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    read: impl FnOnce(&DiskCache, Judge<'_>) -> FileOutcome,
) -> Option<()> {
    cache.set_place(&place.text);
    let disk = disk?;
    let reads_as = |kind: &str, body: &[u8]| provider.reads_as(kind, body);
    let judge = Judge {
        place: &place.text,
        now,
        reads_as: &reads_as,
    };
    for answer in read(disk, judge).answers {
        let place = &place.text;
        cache.step(Event::FileLoaded { place, answer });
    }
    Some(())
}

/// The alert list of a place whose alerts come from `provider` while its
/// forecast comes from another one: the alert file of `provider` alone is
/// read at start into the memory cache, which already holds the place's
/// forecast answers, and gives the list when it is usable. The file is
/// judged as the read of the whole folder judges it: an unusable file is
/// removed, and a link is neither read nor removed.
pub fn lent_alerts_at_start(
    provider: &dyn Provider,
    disk: Option<&DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
) -> Option<AlertList> {
    let alerts = provider.alerts()?;
    let kind = alerts.alert_kind();
    load_files(provider, disk, place, now, cache, |disk, judge| {
        disk.step(FileEvent::ReadKind { judge, kind }, disk.job_flag())
    })?;
    alerts.cached_alerts(place, cache)
}

/// One round for a place: the provider's fetch, then the round's changes
/// to the disk. The round's result does not depend on the disk: a file
/// that cannot be written leaves the new answers in memory and the model
/// as it is. A round abandoned while it ran, because the place changed,
/// writes nothing, so that the files of the new place are never replaced
/// by the late answers of the old one, and it sends no request after the
/// flag is set.
pub fn round(
    provider: &dyn Provider,
    disk: Option<&DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    abandoned: &AtomicBool,
) -> Result<Forecast, ProviderError> {
    let result = fetch(provider, place, now, cache, abandoned);
    end_requests(disk, cache, abandoned);
    result
}

/// The alert list that the alert file read at start gives, when the
/// provider gives alerts and the file was usable. It is used fresh or not:
/// the first round asks again when it is no longer fresh.
pub fn alerts_at_start(
    provider: &dyn Provider,
    place: &Place,
    cache: &MemoryCache,
) -> Option<AlertList> {
    provider.alerts()?.cached_alerts(place, cache)
}

/// The alert request that ends a round, then its change to the disk, with
/// the same rules as `round`: the result does not depend on the disk, and
/// the request of a place that is no longer the configured one writes
/// nothing, so that a late answer never replaces the new place's file. An
/// alert request abandoned before it is sent is not sent at all.
pub fn alerts_round(
    alerts: &dyn AlertProvider,
    disk: Option<&DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    abandoned: &AtomicBool,
) -> Result<AlertList, ProviderError> {
    let result = fetch_alerts(alerts, place, now, cache, abandoned);
    end_requests(disk, cache, abandoned);
    result
}

/// Ends the requests of a job: what the disk owes for them is taken from
/// the cache, with the place the cache is bound to, so that nothing passes
/// to the next job, and written unless the job was abandoned.
pub fn end_requests(disk: Option<&DiskCache>, cache: &mut MemoryCache, abandoned: &AtomicBool) {
    let journal = cache.end_requests();
    if let (Some(disk), Some(journal)) = (disk, journal) {
        let changes = FileEvent::Changes {
            place: &journal.place,
            changes: &journal.changes,
        };
        disk.step(changes, Some(abandoned));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{mode, names_in, scratch};

    const AT: Time = Time::from_unix(1_795_483_945);

    fn sample(kind: &str, body: &str) -> Cached {
        Cached {
            url: format!("https://example.com/{kind}"),
            kind: kind.to_owned(),
            body: body.as_bytes().to_vec(),
            fetched_at: AT,
            fresh_until: AT.plus(3600),
        }
    }

    // A written file sits in a folder made for the user only, is readable
    // by the user only, and leaves no partial file behind; read back, it
    // gives the answer with its own times, and a removal takes it away.
    #[test]
    fn a_written_file_is_private_whole_and_reads_back() {
        let folder = scratch("disk-written").join("cache");
        let disk = DiskCache::new(folder.clone(), "sample");
        let cached = sample("daily", "{\"days\": [1, 2]}");
        assert!(disk.apply("1.00,2.00", &[DiskChange::Write(cached.clone())]));

        assert_eq!(mode(&folder), 0o700);
        let file = folder.join("sample-daily.json");
        assert_eq!(mode(&file), 0o600);
        assert_eq!(names_in(&folder), ["sample-daily.json"]);

        let read = disk.load("1.00,2.00", AT.plus(60), &|_, _| true);
        assert_eq!(read, [cached]);

        assert!(disk.apply("1.00,2.00", &[DiskChange::Remove("daily".to_owned())]));
        assert!(!file.exists());
        assert!(disk.apply("1.00,2.00", &[DiskChange::Remove("daily".to_owned())]));
    }

    // A file within the limits of its age is used: fetched 7 days before
    // now, or 5 minutes after it. A second more either way, a body that
    // the provider does not read, a stray file and a file named for
    // another kind are all removed.
    #[test]
    fn files_are_used_only_within_their_limits() {
        let folder = scratch("disk-limits");
        let disk = DiskCache::new(folder.clone(), "sample");
        let place = "1.00,2.00";
        let fits = |now: Time| {
            disk.apply(place, &[DiskChange::Write(sample("daily", "{}"))]);
            disk.load(place, now, &|_, _| true).len() == 1
        };
        assert!(fits(AT.plus(7 * 86400)));
        assert!(!fits(AT.plus(7 * 86400 + 1)));
        assert!(fits(AT.plus(-300)));
        assert!(!fits(AT.plus(-301)));

        disk.apply(place, &[DiskChange::Write(sample("daily", "{}"))]);
        assert!(disk.load(place, AT, &|_, _| false).is_empty());
        assert!(!folder.join("sample-daily.json").exists());

        disk.apply(place, &[DiskChange::Write(sample("daily", "{}"))]);
        fs::rename(
            folder.join("sample-daily.json"),
            folder.join("sample-hourly.json"),
        )
        .unwrap();
        fs::write(folder.join(".sample-daily.json.1.partial"), "{").unwrap();
        assert!(disk.load(place, AT, &|_, _| true).is_empty());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    }

    // A file whose freshness is missing, or written in another form than
    // the one the files are written in (with an offset, or with fractions
    // of a second), is not used and is removed, so that its lifetime is
    // never guessed.
    #[test]
    fn a_file_without_its_freshness_in_its_one_form_is_removed() {
        let folder = scratch("disk-fresh-until");
        let disk = DiskCache::new(folder.clone(), "sample");
        let place = "1.00,2.00";
        let file = folder.join("sample-daily.json");
        let written = AT.plus(3600).to_string();
        assert!(written.ends_with('Z'));
        let offset = written.replace('Z', "+00:00");
        let fractions = written.replace('Z', ".5Z");
        let forms = [None, Some(offset.as_str()), Some(fractions.as_str())];

        for form in forms {
            disk.apply(place, &[DiskChange::Write(sample("daily", "{}"))]);
            let mut value: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
            assert_eq!(value["fresh_until"], written.as_str());
            let fields = value.as_object_mut().unwrap();
            match form {
                Some(text) => fields.insert("fresh_until".to_owned(), text.into()),
                None => fields.remove("fresh_until"),
            };
            fs::write(&file, serde_json::to_vec(&value).unwrap()).unwrap();
            assert!(disk.load(place, AT, &|_, _| true).is_empty(), "{form:?}");
            assert!(!file.exists(), "{form:?}");
        }
    }

    // The folder comes from the two variables alone: an absolute
    // XDG_CACHE_HOME gives its own folder; a relative one, or none, gives
    // the folder under HOME; a HOME that is unset, empty or relative counts
    // as no HOME, and with neither there is no folder, never one under the
    // working folder.
    #[test]
    fn the_cache_folder_comes_from_the_two_variables() {
        let app = crate::applet::APP_ID;
        let folder = |xdg: Option<&str>, home: Option<&str>| {
            cache_folder(xdg.map(OsStr::new), home.map(OsStr::new))
        };
        let in_xdg = Some(PathBuf::from(format!("/var/cache/u/{app}")));
        let in_home = Some(PathBuf::from(format!("/home/u/.cache/{app}")));
        assert_eq!(folder(Some("/var/cache/u"), Some("/home/u")), in_xdg);
        assert_eq!(folder(Some("/var/cache/u"), None), in_xdg);
        assert_eq!(folder(Some("cache"), Some("/home/u")), in_home);
        assert_eq!(folder(Some(""), Some("/home/u")), in_home);
        assert_eq!(folder(None, Some("/home/u")), in_home);
        assert_eq!(folder(None, None), None);
        assert_eq!(folder(Some("cache"), None), None);
        assert_eq!(folder(None, Some("")), None);
        assert_eq!(folder(None, Some("home/u")), None);
    }

    // A cache folder whose path runs through a plain file cannot be made,
    // by any user; the change fails, with no panic.
    #[test]
    fn a_folder_that_cannot_be_made_fails_the_change_only() {
        let base = scratch("disk-unwritable");
        fs::write(base.join("file"), "").unwrap();
        let disk = DiskCache::new(base.join("file/cache"), "sample");
        let made = disk.apply("1.00,2.00", &[DiskChange::Write(sample("daily", "{}"))]);
        assert!(!made);
        assert!(disk.load("1.00,2.00", AT, &|_, _| true).is_empty());
    }
}

/// Tests of the one step of the cache folder: each kind of entry under
/// each event, with the recorded cache files of Denver (a good hourly
/// file and three that are refused) and a good alert file of the coast of
/// Washington. The provider here keeps two kinds, `hourly` and `alerts`.
#[cfg(test)]
mod step_tests {
    use super::*;
    use crate::test_values::{Fields, time_of};
    use crate::testing::v02::{expected, scenario};
    use crate::testing::{ReadOnlyFolder, data, make_fifo, mode, names_in, overlay, scratch};
    use std::thread;
    use std::time::Duration;

    const DENVER: &str = "39.74,-104.99";
    const COAST: &str = "46.97,-124.16";
    /// The identity of the provider whose recorded cache files these tests
    /// read, taken from the files themselves.
    fn provider() -> &'static str {
        static PROVIDER: LazyLock<String> = LazyLock::new(|| {
            let file = fs::read(data("expected/cache/hourly-good.json")).unwrap();
            let value: Value = serde_json::from_slice(&file).unwrap();
            value["provider"].as_str().unwrap().to_owned()
        });
        &PROVIDER
    }

    /// The name of that provider's file of the kind `hourly`.
    fn hourly_file() -> &'static str {
        static NAME: LazyLock<String> = LazyLock::new(|| format!("{}-hourly.json", provider()));
        &NAME
    }

    /// The name of that provider's file of the kind `alerts`.
    fn alerts_file() -> &'static str {
        static NAME: LazyLock<String> = LazyLock::new(|| format!("{}-alerts.json", provider()));
        &NAME
    }

    /// A minute after the recorded Denver files were fetched.
    fn denver_now() -> Time {
        time_of("2026-11-24T01:32:47Z")
    }

    /// A minute after the recorded alert file was fetched.
    fn coast_now() -> Time {
        time_of("2026-11-24T20:37:49Z")
    }

    fn reads_any(_: &str, _: &[u8]) -> bool {
        true
    }

    fn judge(place: &str, now: Time) -> Judge<'_> {
        Judge {
            place,
            now,
            reads_as: &reads_any,
        }
    }

    fn denver() -> Judge<'static> {
        judge(DENVER, denver_now())
    }

    fn recorded(name: &str) -> PathBuf {
        data(&format!("expected/cache/{name}"))
    }

    fn good_alerts() -> PathBuf {
        overlay("expected/alerts/cache/alerts-good.json")
    }

    /// Puts a copy of a recorded file under `name` in `folder`.
    fn put(folder: &Path, recorded: &Path, name: &str) {
        fs::copy(recorded, folder.join(name)).unwrap();
    }

    /// A link named `name` to a copy of a usable recorded file kept
    /// outside the folder, whose path it gives.
    fn link(folder: &Path, recorded: &Path, name: &str) -> PathBuf {
        let outside = folder.with_extension("outside");
        fs::create_dir_all(&outside).unwrap();
        let target = outside.join(name);
        fs::copy(recorded, &target).unwrap();
        std::os::unix::fs::symlink(&target, folder.join(name)).unwrap();
        target
    }

    fn state(disk: &DiskCache, name: &str, judge: &Judge<'_>) -> FileState {
        disk.classify(OsStr::new(name), Some(judge))
    }

    fn is_usable(state: &FileState) -> bool {
        matches!(state, FileState::Usable(_))
    }

    /// The change that writes the answer of the recorded good hourly file.
    fn write_hourly() -> DiskChange {
        let disk = DiskCache::new(PathBuf::new(), provider());
        let good = recorded("hourly-good.json");
        DiskChange::Write(disk.read(&good, hourly_file(), &denver()).unwrap())
    }

    fn remove(kind: &str) -> DiskChange {
        DiskChange::Remove(kind.to_owned())
    }

    fn changes(disk: &DiskCache, changes: &[DiskChange], flag: bool) -> FileOutcome {
        let flag = AtomicBool::new(flag);
        disk.step(
            FileEvent::Changes {
                place: DENVER,
                changes,
            },
            Some(&flag),
        )
    }

    fn is_link(path: &Path) -> bool {
        path.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
    }

    fn read_folder(disk: &DiskCache, judge: Judge<'_>, flag: Option<&AtomicBool>) -> FileOutcome {
        disk.step(FileEvent::ReadFolder { judge, left: &[] }, flag)
    }

    fn read_kind(
        disk: &DiskCache,
        judge: Judge<'_>,
        kind: &str,
        flag: Option<&AtomicBool>,
    ) -> FileOutcome {
        disk.step(FileEvent::ReadKind { judge, kind }, flag)
    }

    fn logged() -> usize {
        crate::take_logged().len()
    }

    // The changes of a job, by the state of the name. With the job's flag
    // set nothing changes. A write makes a usable file, readable by the
    // user only, of an unusable file, a usable one, a missing name and a
    // link, whose target stays as it was. A remove takes a usable file, an
    // unusable one and a link, but not the link's target, and counts a
    // missing name as removed with no log line. A folder and a named pipe
    // of the name stay under a write and a remove, with one log line each,
    // and no new file is left behind.
    #[test]
    fn the_changes_of_a_job_follow_the_state_of_each_name() {
        let folder = scratch("step-changes");
        let disk = DiskCache::new(folder.clone(), provider());
        let hourly = folder.join(hourly_file());
        put(&folder, &recorded("hourly-broken.json"), hourly_file());
        put(&folder, &recorded("hourly-good.json"), alerts_file());
        crate::take_logged();

        changes(&disk, &[write_hourly(), remove("alerts")], true);
        assert!(matches!(
            state(&disk, hourly_file(), &denver()),
            FileState::Unusable(_)
        ));
        assert!(folder.join(alerts_file()).exists());

        for _ in 0..2 {
            assert!(changes(&disk, &[write_hourly()], false).all_made);
            assert!(is_usable(&state(&disk, hourly_file(), &denver())));
            assert_eq!(mode(&hourly), 0o600);
        }
        fs::remove_file(&hourly).unwrap();
        assert!(changes(&disk, &[write_hourly()], false).all_made);
        assert!(is_usable(&state(&disk, hourly_file(), &denver())));
        fs::remove_file(&hourly).unwrap();
        let target = link(&folder, &recorded("hourly-broken.json"), hourly_file());
        assert!(changes(&disk, &[write_hourly()], false).all_made);
        assert!(!is_link(&hourly));
        assert!(is_usable(&state(&disk, hourly_file(), &denver())));
        assert_eq!(
            fs::read(&target).unwrap(),
            fs::read(recorded("hourly-broken.json")).unwrap()
        );
        assert_eq!(logged(), 0);

        assert!(changes(&disk, &[remove("hourly")], false).all_made);
        assert_eq!(state(&disk, hourly_file(), &denver()), FileState::Missing);
        put(&folder, &recorded("hourly-broken.json"), hourly_file());
        assert!(changes(&disk, &[remove("hourly")], false).all_made);
        assert_eq!(state(&disk, hourly_file(), &denver()), FileState::Missing);
        let target = link(&folder, &recorded("hourly-good.json"), hourly_file());
        assert!(changes(&disk, &[remove("hourly")], false).all_made);
        assert_eq!(state(&disk, hourly_file(), &denver()), FileState::Missing);
        assert!(target.exists());
        assert!(changes(&disk, &[remove("hourly")], false).all_made);
        assert_eq!(logged(), 0);

        for make in [|p: &Path| fs::create_dir(p).unwrap(), make_fifo] {
            make(&hourly);
            for change in [write_hourly(), remove("hourly")] {
                assert!(!changes(&disk, &[change], false).all_made);
                assert_eq!(state(&disk, hourly_file(), &denver()), FileState::NotOurs);
                assert_eq!(logged(), 1);
            }
            let _ = fs::remove_dir(&hourly).or_else(|_| fs::remove_file(&hourly));
        }
        assert_eq!(names_in(&folder), [alerts_file()]);
    }

    // The read of the folder and the read of one kind, by the state of
    // each name. A usable file gives its answer and stays, also for a read
    // whose job was abandoned. Each of the three refused recorded files is
    // removed with one log line, but a read whose job was abandoned leaves
    // it with no line. A folder, a named pipe and a link to a usable file
    // are neither read nor removed, and a missing name gives nothing.
    #[test]
    fn the_reads_at_start_follow_the_state_of_each_name() {
        let folder = scratch("step-reads");
        let disk = DiskCache::new(folder.clone(), provider());
        let hourly = folder.join(hourly_file());
        let set = AtomicBool::new(true);
        crate::take_logged();

        put(&folder, &recorded("hourly-good.json"), hourly_file());
        for outcome in [
            read_folder(&disk, denver(), None),
            read_kind(&disk, denver(), "hourly", None),
            read_folder(&disk, denver(), Some(&set)),
            read_kind(&disk, denver(), "hourly", Some(&set)),
        ] {
            let kinds: Vec<&str> = outcome.answers.iter().map(|a| a.kind.as_str()).collect();
            assert_eq!(kinds, ["hourly"]);
        }
        assert!(is_usable(&state(&disk, hourly_file(), &denver())));
        assert_eq!(logged(), 0);

        for refused in [
            "hourly-broken.json",
            "hourly-version-0.json",
            "hourly-old.json",
        ] {
            for one_kind in [false, true] {
                let read = |flag| match one_kind {
                    true => read_kind(&disk, denver(), "hourly", flag),
                    false => read_folder(&disk, denver(), flag),
                };
                put(&folder, &recorded(refused), hourly_file());
                assert!(read(Some(&set)).answers.is_empty());
                let left = state(&disk, hourly_file(), &denver());
                assert!(matches!(left, FileState::Unusable(_)), "{refused}");
                assert_eq!(logged(), 0, "{refused}");
                let outcome = read(None);
                assert!(outcome.answers.is_empty() && outcome.all_made);
                assert_eq!(state(&disk, hourly_file(), &denver()), FileState::Missing);
                assert_eq!(logged(), 1, "{refused} {one_kind}");
            }
        }

        let target = link(&folder, &recorded("hourly-good.json"), hourly_file());
        assert!(disk.read(&target, hourly_file(), &denver()).is_ok());
        // First the link, then a folder, then a named pipe.
        for make in [
            |_: &Path| {},
            |p: &Path| fs::create_dir(p).unwrap(),
            make_fifo,
        ] {
            make(&hourly);
            let before = names_in(&folder);
            assert!(read_folder(&disk, denver(), None).answers.is_empty());
            assert!(
                read_kind(&disk, denver(), "hourly", None)
                    .answers
                    .is_empty()
            );
            assert_eq!(names_in(&folder), before);
            assert_eq!(logged(), 0);
            let _ = fs::remove_dir(&hourly).or_else(|_| fs::remove_file(&hourly));
        }

        assert_eq!(names_in(&folder), Vec::<String>::new());
        assert!(read_folder(&disk, denver(), None).answers.is_empty());
        assert!(
            read_kind(&disk, denver(), "alerts", None)
                .answers
                .is_empty()
        );
        assert_eq!(logged(), 0);
    }

    // The removal of kinds, from Restore Defaults and from a read at start
    // whose job goes on: a usable file, an unusable one and a link go, the
    // link's target stays; a missing name gives no log line, and a folder
    // of a kind's name stays with one. From a read at start whose job was
    // abandoned, nothing goes and nothing is logged.
    #[test]
    fn the_removal_of_kinds_follows_the_state_of_each_name() {
        let folder = scratch("step-removals");
        let disk = DiskCache::new(folder.clone(), provider());
        let job = Abandon::default();
        let in_job = disk.in_job(&job);
        crate::take_logged();

        for remover in [&disk, &in_job] {
            put(&folder, &recorded("hourly-good.json"), hourly_file());
            put(&folder, &recorded("hourly-good.json"), alerts_file());
            assert!(is_usable(&state(&disk, hourly_file(), &denver())));
            assert!(matches!(
                state(&disk, alerts_file(), &denver()),
                FileState::Unusable(_)
            ));
            remover.remove_kinds(&["hourly", "alerts"]);
            assert_eq!(names_in(&folder), Vec::<String>::new());
            remover.remove_kinds(&["hourly", "alerts"]);
            let target = link(&folder, &recorded("hourly-good.json"), hourly_file());
            remover.remove_kinds(&["hourly"]);
            assert_eq!(state(&disk, hourly_file(), &denver()), FileState::Missing);
            assert!(target.exists());
            assert_eq!(logged(), 0);
            fs::create_dir(folder.join(alerts_file())).unwrap();
            remover.remove_kinds(&["alerts"]);
            assert_eq!(state(&disk, alerts_file(), &denver()), FileState::NotOurs);
            assert_eq!(logged(), 1);
            fs::remove_dir(folder.join(alerts_file())).unwrap();
        }

        job.set();
        put(&folder, &recorded("hourly-good.json"), hourly_file());
        put(&folder, &recorded("hourly-broken.json"), alerts_file());
        in_job.remove_kinds(&["hourly", "alerts"]);
        assert_eq!(names_in(&folder), [alerts_file(), hourly_file()]);
        assert_eq!(logged(), 0);
    }

    /// The names in the cache folder at the start of a restore case.
    fn start_names(case: &str) -> Vec<String> {
        let case = expected(&format!("expected/settings/restore/{case}.json"));
        let names = case["start"].texts("cache_folder").into_iter();
        names.map(str::to_owned).collect()
    }

    // The cache folder of the restore case with every file holds each name of
    // its start, but the hourly file of the first provider is a symbolic link
    // to a file outside the folder, its forecast file is a folder and its
    // observation file is a named pipe. Removing the files of every kind of
    // both providers, as a restore of the defaults does, removes the link and
    // not its target, leaves the folder and the pipe with one log line each,
    // and removes the plain files of the kinds, the second provider's among
    // them; the other files stay. In the case with damaged files the names of
    // the kinds that have no entry give no log line. The file names come from
    // the identities of the providers, so that this file names no service.
    #[test]
    fn a_removal_takes_a_link_not_its_target_and_leaves_a_folder() {
        let root = scratch("remove-kinds-of-both-providers");
        let folder = root.join("cache");
        fs::create_dir_all(&folder).unwrap();
        let target = root.join("outside.json");
        fs::write(&target, "{}").unwrap();
        let both =
            crate::provider::Providers::over(Box::new(scenario(&[])), Box::new(scenario(&[])));
        let providers = both.all();
        let [first, second] = providers else {
            panic!("two providers");
        };
        let first_file = |kind: &str| format!("{}-{kind}.json", first.identity());
        let (hourly, forecast) = (first_file("hourly"), first_file("forecast"));
        let observation = first_file("observation");
        let names = start_names("everything-set");
        assert!(names.contains(&format!("{}-forecast.json", second.identity())));
        for name in &names {
            if *name == hourly {
                std::os::unix::fs::symlink(&target, folder.join(name)).unwrap();
            } else if *name == forecast {
                fs::create_dir(folder.join(name)).unwrap();
            } else if *name == observation {
                make_fifo(&folder.join(name));
            } else {
                fs::write(folder.join(name), "{}").unwrap();
            }
        }

        crate::take_logged();
        for provider in providers {
            DiskCache::new(folder.clone(), provider.identity()).remove_kinds(provider.kinds());
        }
        let logged = crate::take_logged();
        assert_eq!(logged.len(), 2, "{logged:?}");
        assert!(logged[0].contains(&forecast), "{logged:?}");
        assert!(logged[1].contains(&observation), "{logged:?}");
        assert!(target.exists());
        assert!(fs::symlink_metadata(folder.join(&hourly)).is_err());
        assert!(folder.join(&forecast).is_dir());
        assert_eq!(
            names_in(&folder),
            [
                "notes.txt",
                forecast.as_str(),
                observation.as_str(),
                "viewed-alerts.json"
            ]
        );

        let folder = root.join("broken");
        fs::create_dir_all(&folder).unwrap();
        let names = start_names("broken-files");
        for name in &names {
            fs::write(folder.join(name), "{}").unwrap();
        }
        for provider in providers {
            DiskCache::new(folder.clone(), provider.identity()).remove_kinds(provider.kinds());
        }
        assert_eq!(crate::take_logged(), Vec::<String>::new());
        assert!(!folder.join(&hourly).exists());
    }

    // In a folder that cannot be written no entry changes, and each change
    // that is tried gives one log line: a write over a missing name, a
    // usable file and a link, whose target stays; a remove of a job and a
    // removal of kinds from Restore Defaults of a usable file, an unusable
    // one and a link. The read of an unusable file, by the read of the
    // folder or of one kind, gives the line of the refused file and the
    // line of the removal that failed.
    #[test]
    fn a_folder_that_cannot_be_written_keeps_every_entry_with_a_log_line() {
        let folder = scratch("step-read-only");
        let disk = DiskCache::new(folder.clone(), provider());
        let hourly = folder.join(hourly_file());
        crate::take_logged();

        for setup in ["usable", "unusable", "link"] {
            let target = match setup {
                "usable" => {
                    put(&folder, &recorded("hourly-good.json"), hourly_file());
                    None
                }
                "unusable" => {
                    put(&folder, &recorded("hourly-old.json"), hourly_file());
                    None
                }
                _ => Some(link(&folder, &recorded("hourly-good.json"), hourly_file())),
            };
            let before = (
                state(&disk, hourly_file(), &denver()),
                fs::read(&hourly).unwrap(),
            );
            let target_before = target.as_ref().map(|t| fs::read(t).unwrap());
            {
                let _read_only = ReadOnlyFolder::new(&folder);
                assert!(!changes(&disk, &[remove("hourly")], false).all_made);
                assert_eq!(logged(), 1, "{setup}");
                disk.remove_kinds(&["hourly"]);
                assert_eq!(logged(), 1, "{setup}");
                if setup == "unusable" {
                    assert!(!read_folder(&disk, denver(), None).all_made);
                    assert_eq!(logged(), 2);
                    assert!(!read_kind(&disk, denver(), "hourly", None).all_made);
                    assert_eq!(logged(), 2);
                } else {
                    assert!(!changes(&disk, &[write_hourly()], false).all_made);
                    assert_eq!(logged(), 1, "{setup}");
                }
            }
            let after = (
                state(&disk, hourly_file(), &denver()),
                fs::read(&hourly).unwrap(),
            );
            assert_eq!(after, before, "{setup}");
            assert_eq!(is_link(&hourly), setup == "link");
            assert_eq!(target.map(|t| fs::read(t).unwrap()), target_before);
            fs::remove_file(&hourly).unwrap();
        }

        let _read_only = ReadOnlyFolder::new(&folder);
        assert!(!changes(&disk, &[write_hourly()], false).all_made);
        assert_eq!(logged(), 1);
        assert_eq!(state(&disk, hourly_file(), &denver()), FileState::Missing);
    }

    // A write that the end of the process cut short leaves its new file
    // beside the name, whose file stays as it was; the next read of the
    // folder removes the new file with one log line and reads the name.
    #[test]
    fn the_new_file_of_an_interrupted_write_goes_at_the_next_read() {
        let folder = scratch("step-interrupted");
        let disk = DiskCache::new(folder.clone(), provider());
        put(&folder, &recorded("hourly-good.json"), hourly_file());
        let whole = fs::read(recorded("hourly-good.json")).unwrap();
        let partial = format!(".{}.4242.partial", hourly_file());
        fs::write(folder.join(&partial), &whole[..whole.len() / 2]).unwrap();
        crate::take_logged();

        assert!(matches!(
            state(&disk, &partial, &denver()),
            FileState::Unusable(_)
        ));
        let outcome = read_folder(&disk, denver(), None);
        assert_eq!(outcome.answers.len(), 1);
        assert_eq!(names_in(&folder), [hourly_file()]);
        assert_eq!(logged(), 1);
    }

    // A link named for the alert kind that points to a usable alert file,
    // a folder of that name, and the store of the read alerts are neither
    // read nor removed, by the read of the folder or by the read of one
    // kind. The store has the form of the file of the kind `alerts` of a
    // provider named `viewed`, and a cache of that provider reads it as
    // the read of one kind.
    #[test]
    fn a_read_at_start_leaves_every_entry_that_is_not_ours() {
        let folder = scratch("step-not-ours");
        let coast = || judge(COAST, coast_now());
        let disk = DiskCache::new(folder.clone(), provider());
        let store = DiskCache::new(folder.clone(), "viewed");
        let target = link(&folder, &good_alerts(), alerts_file());
        assert!(disk.read(&target, alerts_file(), &coast()).is_ok());
        put(&folder, &good_alerts(), crate::viewed::FILE_NAME);
        crate::take_logged();

        for make in [|_: &Path| {}, |p: &Path| fs::create_dir(p).unwrap()] {
            make(&folder.join(alerts_file()));
            let before = names_in(&folder);
            for reader in [&disk, &store] {
                assert!(read_folder(reader, coast(), None).answers.is_empty());
                assert!(
                    read_kind(reader, coast(), "alerts", None)
                        .answers
                        .is_empty()
                );
            }
            assert_eq!(names_in(&folder), before);
            assert_eq!(logged(), 0);
            let _ = fs::remove_file(folder.join(alerts_file()));
        }
        assert!(target.exists());
    }

    // The changes of a job whose flag is set change no entry. With no
    // cache folder, the end of a job's requests takes what the memory
    // cache owed and writes nothing anywhere, and the next job owes none
    // of it.
    #[test]
    fn the_changes_of_an_abandoned_job_or_with_no_folder_change_nothing() {
        let folder = scratch("step-no-change");
        let disk = DiskCache::new(folder.clone(), provider());
        put(&folder, &recorded("hourly-broken.json"), hourly_file());
        put(&folder, &good_alerts(), alerts_file());
        let before: Vec<Vec<u8>> = [hourly_file(), alerts_file()]
            .iter()
            .map(|n| fs::read(folder.join(n)).unwrap())
            .collect();

        let mut cache = owing(&folder);
        end_requests(Some(&disk), &mut cache, &AtomicBool::new(true));
        changes(&disk, &[write_hourly(), remove("alerts")], true);
        let after: Vec<Vec<u8>> = [hourly_file(), alerts_file()]
            .iter()
            .map(|n| fs::read(folder.join(n)).unwrap())
            .collect();
        assert_eq!(after, before);

        let mut cache = owing(&folder);
        end_requests(None, &mut cache, &AtomicBool::new(false));
        assert_eq!(cache.take_disk_changes(), []);
        assert_eq!(names_in(&folder), [alerts_file(), hourly_file()]);
    }

    /// A memory cache bound to Denver that owes the disk the write of one
    /// hourly answer.
    fn owing(folder: &Path) -> MemoryCache {
        let url = folder.join("hourly").display().to_string();
        let mut cache = MemoryCache::new();
        cache.set_place(DENVER);
        let response = crate::http::Response {
            status: 200,
            headers: Vec::new(),
            body: b"{}".to_vec(),
            received_at: denver_now(),
        };
        cache.add(&url, "hourly", &response, 3600);
        cache.keep_on_disk(&url);
        cache
    }

    // A write that fails at the rename, after its new file is complete,
    // leaves the old file of the name whole and no new file beside it.
    #[test]
    fn a_write_that_fails_at_the_rename_leaves_the_old_file_whole() {
        let folder = scratch("step-rename");
        let disk = DiskCache::new(folder.clone(), provider());
        put(&folder, &recorded("hourly-old.json"), hourly_file());
        let before = fs::read(folder.join(hourly_file())).unwrap();
        crate::take_logged();

        RENAME_FAILS.set(true);
        let made = changes(&disk, &[write_hourly()], false).all_made;
        RENAME_FAILS.set(false);
        assert!(!made);
        assert_eq!(fs::read(folder.join(hourly_file())).unwrap(), before);
        assert_eq!(names_in(&folder), [hourly_file()]);
        assert_eq!(logged(), 1);
    }

    // A folder that cannot be written fails the write of a job's answer
    // with one log line, and the answer stays in the memory cache for the
    // job to use.
    #[test]
    fn a_folder_that_cannot_be_written_leaves_the_job_its_answers() {
        let folder = scratch("step-unwritable-job");
        let disk = DiskCache::new(folder.clone(), provider());
        let mut cache = owing(&folder);
        crate::take_logged();
        {
            let _read_only = ReadOnlyFolder::new(&folder);
            end_requests(Some(&disk), &mut cache, &AtomicBool::new(false));
        }
        assert_eq!(logged(), 1);
        assert!(
            cache
                .get(&folder.join("hourly").display().to_string())
                .is_some()
        );
        assert_eq!(names_in(&folder), Vec::<String>::new());
    }

    /// Whether `step` is still waiting after a while, which it does only
    /// while something else holds the queue.
    fn waits<T>(step: &thread::ScopedJoinHandle<'_, T>) -> bool {
        thread::sleep(Duration::from_millis(200));
        !step.is_finished()
    }

    // While the queue of the folder is held, a removal of kinds from
    // Restore Defaults, and a read at start and its removal of kinds that
    // would each remove a file, wait. The flag of the read's job, set
    // while they wait, is read after the queue is free: the read and its
    // removal remove nothing, and the removal from Restore Defaults then
    // runs.
    #[test]
    fn the_removals_of_a_read_at_start_wait_for_the_queue_and_read_the_flag_after_it() {
        let folder = scratch("step-queue");
        let disk = DiskCache::new(folder.clone(), provider());
        let job = Abandon::default();
        let in_job = disk.in_job(&job);
        put(&folder, &recorded("hourly-broken.json"), hourly_file());
        put(&folder, &good_alerts(), alerts_file());

        thread::scope(|scope| {
            let held = disk.hold();
            let read = scope.spawn(|| read_folder(&in_job, denver(), in_job.job_flag()));
            let removal = scope.spawn(|| in_job.remove_kinds(&["alerts"]));
            assert!(waits(&read) && waits(&removal));
            job.set();
            drop(held);
            read.join().unwrap();
            removal.join().unwrap();
        });
        assert_eq!(names_in(&folder), [alerts_file(), hourly_file()]);

        thread::scope(|scope| {
            let held = disk.hold();
            let restore = scope.spawn(|| disk.remove_kinds(&["hourly", "alerts"]));
            assert!(waits(&restore));
            assert_eq!(names_in(&folder), [alerts_file(), hourly_file()]);
            drop(held);
            restore.join().unwrap();
        });
        assert_eq!(names_in(&folder), Vec::<String>::new());
    }

    // The cache files of two providers in one folder share one queue: a
    // removal of the files of one provider waits while the cache of the
    // other holds the queue, as it does for each of its writes.
    #[test]
    fn the_providers_of_one_folder_share_one_queue() {
        let folder = scratch("step-one-queue");
        let recorded_provider = DiskCache::new(folder.clone(), provider());
        let other_provider = DiskCache::new(folder.clone(), "another");
        put(&folder, &recorded("hourly-good.json"), hourly_file());

        thread::scope(|scope| {
            let held = other_provider.hold();
            let removal = scope.spawn(|| recorded_provider.remove_kinds(&["hourly"]));
            assert!(waits(&removal));
            assert_eq!(names_in(&folder), [hourly_file()]);
            drop(held);
            removal.join().unwrap();
        });
        assert_eq!(names_in(&folder), Vec::<String>::new());
    }

    // While the queue of the folder is held, the write of a job waits. When
    // the job is abandoned while its write waits, the flag is read after
    // the queue is free and nothing is written; with the flag still clear,
    // the same write makes its file once the queue is free.
    #[test]
    fn the_write_of_a_job_waits_for_the_queue_and_reads_the_flag_after_it() {
        let folder = scratch("step-queue-write");
        let disk = DiskCache::new(folder.clone(), provider());
        let write = [write_hourly()];
        for abandoned in [true, false] {
            let job = Abandon::default();
            let in_job = disk.in_job(&job);
            thread::scope(|scope| {
                let held = disk.hold();
                let step = scope.spawn(|| {
                    let changes = FileEvent::Changes {
                        place: DENVER,
                        changes: &write,
                    };
                    in_job.step(changes, in_job.job_flag())
                });
                assert!(waits(&step), "abandoned: {abandoned}");
                assert_eq!(names_in(&folder), Vec::<String>::new());
                if abandoned {
                    job.set();
                }
                drop(held);
                step.join().unwrap();
            });
            let made: &[&str] = if abandoned { &[] } else { &[hourly_file()] };
            assert_eq!(names_in(&folder), made, "abandoned: {abandoned}");
        }
    }

    // The read of the folder leaves a name that another provider of the
    // place reads, also an unusable file, which it neither reads nor
    // removes; the read of one kind by that provider then reads it.
    #[test]
    fn the_read_of_the_folder_leaves_the_names_of_another_provider() {
        let folder = scratch("step-left");
        let forecast = DiskCache::new(folder.clone(), "another");
        let lender = DiskCache::new(folder.clone(), provider());
        put(&folder, &good_alerts(), alerts_file());
        put(&folder, &recorded("hourly-broken.json"), hourly_file());
        let left = [alerts_file().to_owned(), hourly_file().to_owned()];
        let coast = judge(COAST, coast_now());
        crate::take_logged();

        let read = FileEvent::ReadFolder {
            judge: coast,
            left: &left,
        };
        assert!(forecast.step(read, None).answers.is_empty());
        assert_eq!(names_in(&folder), [alerts_file(), hourly_file()]);
        assert_eq!(logged(), 0);
        let lent = read_kind(&lender, coast, "alerts", None);
        assert_eq!(lent.answers.len(), 1);
    }

    /// A reader that never ends, and counts the bytes taken from it.
    struct Endless(u64);

    impl Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            buf.fill(b' ');
            self.0 += buf.len() as u64;
            Ok(buf.len())
        }
    }

    // The usable recorded hourly file, padded with spaces after its last
    // byte to one byte over 41943040, gives no answer at a read at start:
    // it is removed with one log line that says why. Padded to exactly
    // 41943040 bytes, it is usable. Given a reader that never ends, the
    // read takes one byte more than the bound, and no more.
    #[test]
    fn a_cache_file_over_forty_mebibytes_is_removed_without_being_read() {
        let folder = scratch("step-too-large");
        let disk = DiskCache::new(folder.clone(), provider());
        let padded = |size: usize| {
            let mut bytes = fs::read(recorded("hourly-good.json")).unwrap();
            bytes.resize(size, b' ');
            fs::write(folder.join(hourly_file()), bytes).unwrap();
        };

        padded(41_943_041);
        crate::take_logged();
        assert!(read_folder(&disk, denver(), None).answers.is_empty());
        assert!(names_in(&folder).is_empty());
        let name = hourly_file();
        let removed = format!("cache file {name}: larger than 41943040 bytes; removed");
        assert_eq!(crate::take_logged(), [removed]);

        padded(41_943_040);
        assert_eq!(read_folder(&disk, denver(), None).answers.len(), 1);

        let mut endless = Endless(0);
        let read = read_bounded(&mut endless);
        assert_eq!(read, Err("larger than 41943040 bytes".to_owned()));
        assert_eq!(endless.0, 41_943_041);
    }

    // A listing of the folder that gives a name, an error, a second name
    // and a second error gives the two names in their order and one log
    // line, with the first error alone. An error whose text has a line
    // break, an address with a password and more than 200 characters is
    // logged on one line, with `<url>` for the address, cut to 200.
    #[test]
    fn an_entry_of_the_listing_that_cannot_be_read_is_skipped_with_one_line() {
        let hourly = OsString::from(hourly_file());
        let alerts = OsString::from(alerts_file());
        let listing = vec![
            Ok(hourly.clone()),
            Err(io::Error::other("first failure")),
            Ok(alerts.clone()),
            Err(io::Error::other("second failure")),
        ];
        crate::take_logged();
        assert_eq!(listed_names(listing), [hourly, alerts]);
        let first = "cache folder: an entry cannot be read (first failure)";
        assert_eq!(crate::take_logged(), [first]);

        let tail = "x".repeat(300);
        let long = format!("lost\nat http://user:secret@proxy.test:3128 {tail}");
        assert!(listed_names([Err(io::Error::other(long))]).is_empty());
        let cut = format!("lost at <url> {}", "x".repeat(186));
        let line = format!("cache folder: an entry cannot be read ({cut})");
        assert_eq!(crate::take_logged(), [line]);
    }
}
