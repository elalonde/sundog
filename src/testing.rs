//! Helpers for the tests: the recorded answers and expected results under
//! `tests/data/`, and the comparison of a model with an expected file.
//!
//! The tests never make a network request. A recorded answer is two files:
//! `<name>.json`, the body as received, and `<name>.meta`, lines of
//! `name: value` with the status, the URL asked and the headers.

use crate::http::{KEPT_HEADERS, Response, Transport, TransportError};
use crate::provider::Answer;
use crate::time::{Time, parse_http_date};
use serde_json::Value;
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The 41 conditions that may reach the view, written out here rather than
/// taken from the code, so that a 42nd value in the code fails the tests
/// instead of joining the list.
pub const CONDITIONS: [&str; 41] = [
    "clear",
    "mostly_clear",
    "partly_cloudy",
    "mostly_cloudy",
    "cloudy",
    "windy_clear",
    "windy_mostly_clear",
    "windy_partly_cloudy",
    "windy_mostly_cloudy",
    "windy_cloudy",
    "fog",
    "haze",
    "smoke",
    "dust",
    "showers",
    "showers_mostly_clear",
    "drizzle",
    "rain",
    "freezing_rain",
    "rain_freezing_rain",
    "snow",
    "snow_showers",
    "rain_snow",
    "blizzard",
    "sleet",
    "rain_sleet",
    "snow_sleet",
    "snow_freezing_rain",
    "graupel",
    "snow_grains",
    "thunderstorm",
    "thunderstorm_partly_cloudy",
    "thunderstorm_mostly_clear",
    "hail",
    "tornado",
    "hurricane",
    "tropical_storm",
    "hot",
    "cold",
    "severe",
    "unknown",
];

/// The four conditions that only the WMO weather codes give. No icon code
/// and no forecast text of the first provider maps to them, so its tables
/// never hold them.
pub const CODE_ONLY_CONDITIONS: [&str; 4] = ["drizzle", "snow_showers", "snow_grains", "hail"];

/// The twelve conditions of the earlier, coarser set, which the tables of
/// the first icon set of 0.2 and the popup's words still cover.
pub const TWELVE_CONDITIONS: [&str; 12] = [
    "clear",
    "partly_cloudy",
    "cloudy",
    "fog",
    "showers",
    "rain",
    "snow",
    "sleet",
    "graupel",
    "thunderstorm",
    "severe",
    "unknown",
];

/// The path of a file under `tests/data/`.
pub fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// The folders under `tests/data/` that hold newer forms of its files, at
/// the same paths as their earlier form, from the lowest to the highest:
/// `0.2/` holds the forms of version 0.2, and `0.2r1/` the forms of its
/// revision, which gives each weather code of the service a condition of
/// its own and draws an icon for each.
const LEVELS: [&str; 2] = ["0.2", "0.2r1"];

/// The folder whose revised form is the whole folder at the highest level
/// that has it, rather than a merge with the levels below: the revised
/// icon set leaves out a file of the earlier set, which a merge would
/// bring back.
const WHOLE_FOLDER: &str = "icons/weather";

/// Which forms a test of version 0.2 compares: `Revised`, the forms of the
/// revision, which every test of 0.2 reads; `First`, the forms of 0.2
/// before the revision, which a few tests read to show that the two levels
/// below the revision still read as they did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forms {
    First,
    Revised,
}

impl Forms {
    /// The levels that these forms read, from the lowest to the highest.
    fn levels(self) -> &'static [&'static str] {
        match self {
            Forms::First => &LEVELS[..1],
            Forms::Revised => &LEVELS[..],
        }
    }
}

/// The path of a file under `tests/data/` as a test of version 0.2 reads
/// it in the forms `forms`: the file of the same path at the highest level
/// of those forms that has it, else the file itself. The earlier forms stay
/// at their own paths for the tests that still compare them, so a test that
/// read the path directly, or a level above its forms, would compare the
/// wrong form.
pub fn overlay_in(forms: Forms, name: &str) -> PathBuf {
    forms
        .levels()
        .iter()
        .rev()
        .map(|level| data(&format!("{level}/{name}")))
        .find(|newer| newer.exists())
        .unwrap_or_else(|| data(name))
}

/// The names in a folder under `tests/data/` as a test of version 0.2
/// lists it in the forms `forms`: the names in the folder and in the same
/// folder at each level of those forms, each once and in order. A name in
/// several places is read from the highest by `overlay_in`. The icon folder
/// lists the highest place that has it, alone. A folder that is in no
/// place gives no names.
pub fn overlay_names_in(forms: Forms, folder: &str) -> Vec<String> {
    let mut places = vec![data(folder)];
    places.extend(
        forms
            .levels()
            .iter()
            .map(|level| data(&format!("{level}/{folder}"))),
    );
    if folder.trim_end_matches('/') == WHOLE_FOLDER {
        places.retain(|place| place.is_dir());
        places.drain(..places.len().saturating_sub(1));
    }
    let mut names = std::collections::BTreeSet::new();
    for place in places {
        let Ok(entries) = std::fs::read_dir(&place) else {
            continue;
        };
        for entry in entries {
            names.insert(entry.unwrap().file_name().into_string().unwrap());
        }
    }
    names.into_iter().collect()
}

/// Every file under a folder of `tests/data/` with the extension
/// `extension`, as a test of version 0.2 lists it in the forms `forms`:
/// each name relative to `tests/data/`, from the folder and its subfolders
/// merged with the same folders at the levels of those forms, in name
/// order. Each name is read with `overlay_in`.
pub fn overlay_files_in(forms: Forms, folder: &str, extension: &str) -> Vec<String> {
    let mut out = Vec::new();
    for name in overlay_names_in(forms, folder) {
        let path = format!("{folder}/{name}");
        if overlay_in(forms, &path).is_dir() {
            out.extend(overlay_files_in(forms, &path, extension));
        } else if name.ends_with(&format!(".{extension}")) {
            out.push(path);
        }
    }
    out
}

/// `overlay_in` for the revised forms, which most tests of 0.2 compare.
pub fn overlay(name: &str) -> PathBuf {
    overlay_in(Forms::Revised, name)
}

/// `overlay_names_in` for the revised forms.
pub fn overlay_names(folder: &str) -> Vec<String> {
    overlay_names_in(Forms::Revised, folder)
}

/// `overlay_files_in` for the revised forms.
pub fn overlay_files(folder: &str, extension: &str) -> Vec<String> {
    overlay_files_in(Forms::Revised, folder, extension)
}

/// How a test finds a file under `tests/data/` by its name: `data` for the
/// tests of version 0.1, `overlay` for those of 0.2.
type Resolve = fn(&str) -> PathBuf;

/// A new, empty folder for one test, under the build's `target/tmp/`, so
/// that a test never writes the config or cache folders of the account. The
/// folder is found from the test binary, `target/<profile>/deps/<binary>`,
/// so that it follows a build with its own target folder.
pub fn scratch(name: &str) -> PathBuf {
    let binary = std::env::current_exe().unwrap();
    let target = binary.ancestors().nth(3).unwrap();
    let folder = target.join("tmp/unit-tests").join(name);
    if folder.exists() {
        std::fs::remove_dir_all(&folder).unwrap();
    }
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// The names of the entries of `folder`, in name order.
#[track_caller]
pub fn names_in(folder: impl AsRef<Path>) -> Vec<String> {
    let folder = folder.as_ref();
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => panic!("{}: {error}", folder.display()),
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

/// The permission bits of the file or folder at `path`: who may read it,
/// write it and enter it.
#[track_caller]
pub fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Makes a named pipe at `path`: an entry that is neither a plain file, a
/// link nor a folder, for the tests of what the applet leaves alone.
pub fn make_fifo(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::FileTypeExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a valid C string that lives for the whole call.
    let status = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
    let error = std::io::Error::last_os_error();
    assert_eq!(status, 0, "{}: {error}", path.display());
    assert!(path.symlink_metadata().unwrap().file_type().is_fifo());
}

/// While it lives, a folder in which the test's own thread can make no new
/// file, rename nothing in and remove nothing, whichever account runs the
/// tests.
///
/// Mode 0500 alone refuses root nothing, because root writes past the mode
/// bits, and the tests also run as root (in the CI container) and as root
/// of a user namespace (in the offline build of a release). So the guard
/// also takes `CAP_DAC_OVERRIDE` and `CAP_FOWNER`, the two capabilities
/// that write past the mode bits, out of the effective set of the calling
/// thread. Linux keeps capabilities per thread, so tests that run at the
/// same time on other threads keep theirs; for a user the effective set is
/// already empty and nothing changes. The code under test must therefore
/// run on the thread that made the guard.
///
/// It then tries a probe file in the folder and fails the test when the
/// write is made: a test whose refused write cannot be set up fails rather
/// than passing without its case. When the guard ends, also by a panic, the
/// effective set comes back from the permitted set and the mode goes back
/// to 0700.
pub struct ReadOnlyFolder {
    folder: PathBuf,
}

impl ReadOnlyFolder {
    pub fn new(folder: &Path) -> ReadOnlyFolder {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o500))
            .unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
        // Made before the capabilities change, so that a panic from here on
        // still puts the capabilities and the mode back.
        let guard = ReadOnlyFolder {
            folder: folder.to_path_buf(),
        };
        let mut sets = thread_capabilities().expect("read the thread's capabilities");
        sets[0].effective &= !(1 << CAP_DAC_OVERRIDE | 1 << CAP_FOWNER);
        set_thread_capabilities(&sets).expect("drop the capabilities that write past modes");
        match std::fs::write(folder.join("read-only-probe"), b"") {
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => guard,
            Err(error) => panic!("{}: the probe write failed: {error}", folder.display()),
            Ok(()) => panic!(
                "{} took a probe file at mode 0500 with the capabilities that \
                 write past the mode bits dropped, so a refused write cannot \
                 be set up here",
                folder.display()
            ),
        }
    }
}

impl Drop for ReadOnlyFolder {
    fn drop(&mut self) {
        let restored = thread_capabilities().and_then(|mut sets| {
            for set in &mut sets {
                set.effective = set.permitted;
            }
            set_thread_capabilities(&sets)
        });
        let reopened =
            std::fs::set_permissions(&self.folder, std::fs::Permissions::from_mode(0o700));
        // A second panic while the test already unwinds would abort the
        // whole test binary and hide the first one.
        if !std::thread::panicking() {
            restored.expect("put the thread's capabilities back");
            reopened.unwrap_or_else(|error| panic!("{}: {error}", self.folder.display()));
        }
    }
}

/// The bit numbers of the two capabilities, from `linux/capability.h`.
const CAP_DAC_OVERRIDE: u32 = 1;
const CAP_FOWNER: u32 = 3;
/// The layout version of the kernel's capability structures whose sets
/// are 64 bits wide, split over two entries of 32 bits.
const CAPABILITY_VERSION_3: u32 = 0x2008_0522;

#[repr(C)]
struct CapabilityHeader {
    version: u32,
    // Zero names the calling thread.
    pid: libc::c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CapabilitySets {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

/// The capability sets of the calling thread, low bits first. The libc
/// crate has no wrapper for these calls, so they go through `syscall`.
fn thread_capabilities() -> std::io::Result<[CapabilitySets; 2]> {
    let mut header = CapabilityHeader {
        version: CAPABILITY_VERSION_3,
        pid: 0,
    };
    let mut sets = [CapabilitySets::default(); 2];
    // SAFETY: the header and the two entries have the layout that the
    // kernel reads and writes for version 3, and both live for the call.
    let status = unsafe {
        libc::syscall(
            libc::SYS_capget,
            &mut header as *mut CapabilityHeader,
            sets.as_mut_ptr(),
        )
    };
    match status {
        0 => Ok(sets),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// Sets the capability sets of the calling thread only.
fn set_thread_capabilities(sets: &[CapabilitySets; 2]) -> std::io::Result<()> {
    let mut header = CapabilityHeader {
        version: CAPABILITY_VERSION_3,
        pid: 0,
    };
    // SAFETY: as in `thread_capabilities`; the kernel only reads the sets.
    let status = unsafe {
        libc::syscall(
            libc::SYS_capset,
            &mut header as *mut CapabilityHeader,
            sets.as_ptr(),
        )
    };
    match status {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

fn read(resolve: Resolve, name: &str) -> Vec<u8> {
    std::fs::read(resolve(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The rows of a tab-separated file with a header line, each as a map from
/// column name to text. An empty last column is kept as an empty text.
pub fn read_tsv(name: &str) -> Vec<BTreeMap<String, String>> {
    read_tsv_in(data, name)
}

fn read_tsv_in(resolve: Resolve, name: &str) -> Vec<BTreeMap<String, String>> {
    let text = String::from_utf8(read(resolve, name)).unwrap();
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
    lines
        .filter(|line| !line.is_empty())
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            assert!(cells.len() <= header.len(), "{name}: {line}");
            header
                .iter()
                .enumerate()
                .map(|(i, column)| (column.to_string(), cells.get(i).unwrap_or(&"").to_string()))
                .collect()
        })
        .collect()
}

/// A number written so that it reads back to the same bits.
pub fn repr_f64(value: f64) -> String {
    format!("{value:?}")
}

/// Whether a number of the model equals an expected one: within 1e-9 of
/// it, relative to its size once that is above 1. Results that went
/// through other arithmetic, as the expected files did, may differ in the
/// last bits, and a fixed absolute bound would be too tight for large
/// values and too loose for small ones.
pub fn close(got: f64, expected: f64) -> bool {
    (got - expected).abs() <= 1e-9 * expected.abs().max(1.0)
}

/// A recorded answer: its body and the lines of its `.meta` file.
pub struct Recorded {
    pub body: Vec<u8>,
    pub meta: BTreeMap<String, String>,
}

/// Reads the recorded answer `<name>.json` and `<name>.meta`.
pub fn recorded(name: &str) -> Recorded {
    recorded_in(data, name)
}

/// The time of the recorded answer `name` in Unix seconds, from its `Date`
/// header, as the wall clock of a test refresh takes it.
#[track_caller]
pub fn dated(name: &str) -> i64 {
    answered_in(data, name).unix()
}

#[track_caller]
fn answered_in(resolve: Resolve, name: &str) -> Time {
    header_date(name, &recorded_in(resolve, name))
}

/// The time of the `Date` header of the recorded answer `name`, or a panic
/// that names the answer and the text that did not read as a date.
#[track_caller]
fn header_date(name: &str, recorded: &Recorded) -> Time {
    let date = &recorded.meta["date"];
    match parse_http_date(date) {
        Some(time) => time,
        None => panic!("{name}: the date is {date:?}"),
    }
}

fn recorded_in(resolve: Resolve, name: &str) -> Recorded {
    let body = read(resolve, &format!("{name}.json"));
    let meta = String::from_utf8(read(resolve, &format!("{name}.meta"))).unwrap();
    let meta = meta
        .lines()
        .filter_map(|line| line.split_once(": "))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    Recorded { body, meta }
}

/// The lifetime in seconds of a recorded answer, from the expected
/// freshness table of its folder: the alert answers have a table of their
/// own.
fn lifetime(resolve: Resolve, name: &str) -> i64 {
    let file = format!("{name}.json");
    let table = if name.starts_with("alerts/") {
        "expected/alerts/freshness.tsv"
    } else {
        "expected/freshness.tsv"
    };
    read_tsv_in(resolve, table)
        .into_iter()
        .find(|row| row["file"] == file)
        .unwrap_or_else(|| panic!("no lifetime for {file}"))["lifetime_s"]
        .parse()
        .unwrap()
}

/// A recorded answer as the cache gives it to the provider: fetched at the
/// time of its `Date` header, and fresh until then plus its lifetime, but
/// for at least a minute. The tests read it with `v02::answer`.
fn answer_in(resolve: Resolve, name: &str) -> Answer {
    let recorded = recorded_in(resolve, name);
    let fetched_at = header_date(name, &recorded);
    Answer {
        body: recorded.body,
        fetched_at,
        fresh_until: fetched_at.plus(lifetime(resolve, name).max(60)),
    }
}

/// An expected result file, as JSON.
pub fn expected(name: &str) -> Value {
    expected_in(data, name)
}

fn expected_in(resolve: Resolve, name: &str) -> Value {
    serde_json::from_slice(&read(resolve, name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A part of the model in the form of the expected files.
pub fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

/// Collects every difference between `got` and `expected` under `path`:
/// numbers by `close`, every other value exactly. A key that one side
/// lacks and the other writes as `null` is the same absent value: the model
/// leaves some absent fields out of its JSON form, and an expected file may
/// write them as `null`.
pub fn differences(got: &Value, expected: &Value, path: &str, out: &mut Vec<String>) {
    match (got, expected) {
        (Value::Number(g), Value::Number(e)) => {
            let (g, e) = (g.as_f64().unwrap(), e.as_f64().unwrap());
            if !close(g, e) {
                out.push(format!(
                    "{path}: got {}, expected {}",
                    repr_f64(g),
                    repr_f64(e)
                ));
            }
        }
        (Value::Object(g), Value::Object(e)) => {
            for key in g.keys().chain(e.keys().filter(|k| !g.contains_key(*k))) {
                let sub = format!("{path}.{key}");
                match (g.get(key), e.get(key)) {
                    (Some(g), Some(e)) => differences(g, e, &sub, out),
                    (Some(Value::Null), None) | (None, Some(Value::Null)) => {}
                    (Some(_), None) => out.push(format!("{sub}: not in the expected file")),
                    (None, _) => out.push(format!("{sub}: missing")),
                }
            }
        }
        (Value::Array(g), Value::Array(e)) => {
            if g.len() != e.len() {
                out.push(format!("{path}: {} entries, expected {}", g.len(), e.len()));
            }
            for (i, (g, e)) in g.iter().zip(e).enumerate() {
                differences(g, e, &format!("{path}[{i}]"), out);
            }
        }
        (g, e) if g == e => {}
        (g, e) => out.push(format!("{path}: got {g}, expected {e}")),
    }
}

/// Fails, listing the differences, unless `got` matches `expected` field
/// by field.
pub fn assert_matches_expected(got: &Value, expected: &Value) {
    let mut out = Vec::new();
    differences(got, expected, "$", &mut out);
    assert!(
        out.is_empty(),
        "{} differences:\n{}",
        out.len(),
        out.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// A recorded answer as the transport gives it: the status, the headers of
/// its `.meta` and its body, arriving at the time of its `Date` header. A
/// recorded timeout has no answer, and gives none here.
///
/// An answer recorded without a `Date` arrives at the start of the Unix
/// epoch. Only error answers lack one, and the provider never keeps an
/// error answer, so that time is never read; a fixed time keeps the test
/// away from the local clock all the same.
pub fn response(name: &str) -> Option<Response> {
    response_in(data, name)
}

fn response_in(resolve: Resolve, name: &str) -> Option<Response> {
    let recorded = recorded_in(resolve, name);
    let status = recorded.meta["status"].parse().ok()?;
    let headers = KEPT_HEADERS
        .iter()
        .filter_map(|h| Some((h.to_string(), recorded.meta.get(*h)?.clone())))
        .collect();
    let received_at = match recorded.meta.get("date") {
        Some(date) => parse_http_date(date).unwrap(),
        None => Time::from_unix(0),
    };
    Some(Response {
        status,
        headers,
        body: recorded.body,
        received_at,
    })
}

/// One request as the transport received it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

/// Named in a scenario in place of a recorded file, this makes the
/// transport refuse the body of that URL as too large, as the real
/// transport refuses a body over its limit. No recorded file is large
/// enough to be refused, and a test may not make up a body of its own.
pub const TOO_LARGE: &str = "<a body too large to read>";

/// A transport that serves recorded answers, so that a test can run a
/// provider without the network. A test names its scenario: the URLs it
/// expects, each with the recorded file that answers it, or `TOO_LARGE`.
/// The URL of the pair is the one served, whatever URL the file was
/// recorded at, so that a file can stand in for the answer of another URL.
/// A request for any URL outside the scenario fails the test at once, and
/// every request is kept so that the test can check which URLs were asked,
/// in which order, with which headers.
pub struct Scenario {
    pairs: Vec<(String, String)>,
    asked: Mutex<Vec<Asked>>,
    resolve: Resolve,
}

impl Scenario {
    pub fn new(pairs: &[(&str, &str)]) -> Scenario {
        Scenario::with(data, pairs)
    }

    fn with(resolve: Resolve, pairs: &[(&str, &str)]) -> Scenario {
        Scenario {
            pairs: pairs
                .iter()
                .map(|(url, file)| (url.to_string(), file.to_string()))
                .collect(),
            asked: Mutex::new(Vec::new()),
            resolve,
        }
    }

    /// Every request so far, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    /// The URLs of every request so far, in order.
    pub fn urls(&self) -> Vec<String> {
        self.asked().into_iter().map(|a| a.url).collect()
    }
}

impl Transport for Scenario {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        self.asked.lock().unwrap().push(Asked {
            url: url.to_owned(),
            headers: headers
                .iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
        });
        let Some((_, file)) = self.pairs.iter().find(|(u, _)| u == url) else {
            panic!("the test asked {url}, which is not in its scenario");
        };
        if file == TOO_LARGE {
            return Err(TransportError::TooLarge);
        }
        response_in(self.resolve, file)
            .ok_or_else(|| TransportError::Network(format!("{file}: timeout")))
    }
}

/// A provider owns its transport. With a shared scenario as the transport,
/// the test keeps the scenario too, and reads from it what was asked.
impl Transport for Arc<Scenario> {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        self.as_ref().get(url, headers)
    }
}

/// The same helpers for the tests of version 0.2, which read every file
/// under `tests/data/` through `overlay`, so that they compare the revised
/// form of a file wherever it has one, else its 0.2 form.
pub mod v02 {
    use super::*;

    pub fn read_tsv(name: &str) -> Vec<BTreeMap<String, String>> {
        read_tsv_in(overlay, name)
    }

    pub fn recorded(name: &str) -> Recorded {
        recorded_in(overlay, name)
    }

    /// The time of the recorded answer `name`, from its `Date` header, which
    /// is when the test transport delivers it.
    #[track_caller]
    pub fn answered_at(name: &str) -> Time {
        answered_in(overlay, name)
    }

    pub fn answer(name: &str) -> Answer {
        answer_in(overlay, name)
    }

    pub fn expected(name: &str) -> Value {
        expected_in(overlay, name)
    }

    pub fn response(name: &str) -> Option<Response> {
        response_in(overlay, name)
    }

    /// A transport that serves the recorded answers of its scenario read
    /// through `overlay`.
    pub fn scenario(pairs: &[(&str, &str)]) -> Scenario {
        Scenario::with(overlay, pairs)
    }
}

mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeSet;

    // A file is read from the highest level that has it: the revised form,
    // else the 0.2 form, else the file at its own path, for a file at each
    // of the three levels and for files that skip a level. Asked for the
    // first forms, the same paths stop at the 0.2 level, so a file that only
    // the revision has does not exist for them. The earlier forms stay
    // readable at their own paths.
    #[test]
    fn the_overlay_reads_the_highest_level_of_its_forms() {
        let at = |level: &str, name: &str| data(&format!("{level}/{name}"));

        let model = "expected/denver/model.json";
        assert_eq!(overlay(model), at("0.2r1", model));
        assert_eq!(overlay_in(Forms::First, model), at("0.2", model));
        let forms: BTreeSet<Vec<u8>> = [data(model), at("0.2", model), at("0.2r1", model)]
            .iter()
            .map(|path| std::fs::read(path).unwrap())
            .collect();
        assert_eq!(
            forms.len(),
            3,
            "the three forms of the model are not all different"
        );

        let alert_view = "expected/alerts/view/one.json";
        assert!(data(alert_view).exists() && !at("0.2r1", alert_view).exists());
        assert_eq!(overlay(alert_view), at("0.2", alert_view));
        assert_eq!(overlay_in(Forms::First, alert_view), at("0.2", alert_view));

        let only_02 = "alerts/derived/what-line.json";
        assert!(!data(only_02).exists());
        assert_eq!(overlay(only_02), at("0.2", only_02));

        let base = "expected/coordinates.tsv";
        assert!(!at("0.2", base).exists() && !at("0.2r1", base).exists());
        assert_eq!(overlay(base), data(base));
        assert_eq!(overlay_in(Forms::First, base), data(base));

        let no_text = "expected/denver/daily-no-text.json";
        assert!(!at("0.2", no_text).exists());
        assert_eq!(overlay(no_text), at("0.2r1", no_text));
        assert_eq!(overlay_in(Forms::First, no_text), data(no_text));

        let moon = "expected/sky/moon-altitude.tsv";
        assert_eq!(overlay(moon), at("0.2r1", moon));
        assert!(!overlay_in(Forms::First, moon).exists());
    }

    // A listing holds the names of the folder at every level of its forms,
    // each once and in order, and each name reads from the highest level
    // that has it. The icon folder of the revision is listed alone, so the
    // file that the revised set leaves out stays out; the first forms list
    // the icon set of 0.2, with that file. The first forms also leave out a
    // file that only the revision adds.
    #[test]
    fn the_overlay_lists_a_folder_by_its_levels() {
        let names = overlay_names("expected/denver");
        for name in ["model.json", "daily-no-text.json", "daily-legacy.json"] {
            assert!(names.contains(&name.to_owned()), "{name}");
            let path = format!("expected/denver/{name}");
            let highest = ["0.2r1", "0.2"]
                .iter()
                .map(|level| data(&format!("{level}/{path}")))
                .find(|p| p.exists())
                .unwrap_or_else(|| data(&path));
            assert_eq!(overlay(&path), highest, "{name}");
        }

        let sky = overlay_names("expected/sky");
        assert_eq!(
            sky,
            ["moon-altitude.tsv", "moon.tsv", "sun.tsv", "versions.tsv"]
        );
        assert_eq!(
            overlay("expected/sky/versions.tsv"),
            data("0.2r1/expected/sky/versions.tsv")
        );
        assert_eq!(
            overlay_names_in(Forms::First, "expected/sky"),
            ["moon.tsv", "sun.tsv", "versions.tsv"]
        );

        let revised_icons = overlay_names("icons/weather");
        assert_eq!(revised_icons, names_in(data("0.2r1/icons/weather")));
        assert_eq!(revised_icons.len(), 217);
        assert!(!revised_icons.contains(&"sleet.svg".to_owned()));
        assert_eq!(overlay_names("icons/weather/"), revised_icons);
        let first_icons = overlay_names_in(Forms::First, "icons/weather");
        assert_eq!(first_icons, names_in(data("icons/weather")));
        assert_eq!(first_icons.len(), 43);
        assert!(first_icons.contains(&"sleet.svg".to_owned()));
        for name in &first_icons {
            let path = format!("icons/weather/{name}");
            assert_eq!(overlay_in(Forms::First, &path), data(&path), "{name}");
        }
    }

    // The earlier listing rules hold at the levels of 0.2: a name only in
    // the 0.2 level and a name only at its own path are both listed, and a
    // listing of files goes down into the subfolders of every level.
    #[test]
    fn the_overlay_keeps_the_listing_rules_at_every_level() {
        // The answer of one line under the title is only in the overlay,
        // the answer of an ended alert only at its own path.
        let names = overlay_names("alerts/derived");
        assert!(!data("alerts/derived/what-line.json").exists());
        assert!(data("0.2/alerts/derived/what-line.json").exists());
        assert!(names.contains(&"what-line.json".to_owned()));
        assert!(data("alerts/derived/expired.json").exists());
        assert!(!data("0.2/alerts/derived/expired.json").exists());
        assert!(names.contains(&"expired.json".to_owned()));
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(names, sorted);
        assert!(overlay_names("no-such-folder").is_empty());

        let metas = overlay_files("alerts", "meta");
        for name in [
            "alerts/derived/what-line.meta",
            "alerts/live/dallas-one.meta",
        ] {
            assert!(metas.contains(&name.to_owned()), "{name}");
        }
        assert!(metas.iter().all(|name| name.ends_with(".meta")));
        assert!(overlay_files("no-such-folder", "meta").is_empty());
    }

    // A difference of 1e-9 times the size of the expected value, or 1e-9
    // below a size of 1, passes; twice that fails, whatever the sign.
    #[test]
    fn numbers_match_within_a_relative_bound() {
        assert!(close(1e-9, 0.0));
        assert!(!close(2e-9, 0.0));
        assert!(close(0.5 + 0.9e-9, 0.5));
        assert!(!close(0.5 + 2e-9, 0.5));
        let large = 1.0e6;
        assert!(close(large + 0.999e-3, large));
        assert!(close(-large - 0.999e-3, -large));
        assert!(!close(large + 2e-3, large));
        assert!(!close(-large + 2e-3, -large));
        // A difference far above 1e-9 itself still passes for a large value.
        assert!(close(large + 0.5e-3, large));
    }

    // In a comparison of files, a number within the bound matches, null
    // matches only an absent value, a missing key, and texts match only
    // exactly. A key with a value is never matched by a missing one.
    #[test]
    fn files_match_numbers_by_the_bound_and_null_only_with_absent() {
        let expected = json!({"a": 1000.0, "b": null, "c": "2026-11-24T01:00:00Z"});
        let matches = |got: Value| {
            let mut out = Vec::new();
            differences(&got, &expected, "$", &mut out);
            out.is_empty()
        };
        assert!(matches(
            json!({"a": 1000.0 + 0.9e-6, "b": null, "c": "2026-11-24T01:00:00Z"})
        ));
        assert!(!matches(
            json!({"a": 1000.0 + 2e-6, "b": null, "c": "2026-11-24T01:00:00Z"})
        ));
        assert!(!matches(
            json!({"a": 1000.0, "b": 0.0, "c": "2026-11-24T01:00:00Z"})
        ));
        assert!(!matches(
            json!({"a": null, "b": null, "c": "2026-11-24T01:00:00Z"})
        ));
        assert!(matches(json!({"a": 1000.0, "c": "2026-11-24T01:00:00Z"})));
        assert!(matches(
            json!({"a": 1000.0, "b": null, "c": "2026-11-24T01:00:00Z", "d": null})
        ));
        assert!(!matches(json!({"b": null, "c": "2026-11-24T01:00:00Z"})));
        assert!(!matches(
            json!({"a": 1000.0, "b": null, "c": "2026-11-24T01:00:00Z", "d": 0.0})
        ));
        assert!(!matches(
            json!({"a": 1000.0, "b": null, "c": "2026-11-24T01:00:00z"})
        ));
    }

    // The expected Denver model matches itself, and a copy with one
    // temperature off by a tenth of a degree differs in that one field.
    #[test]
    fn the_comparison_finds_a_changed_field_of_the_model() {
        let expected = super::expected("expected/denver/model.json");
        assert_matches_expected(&expected, &expected);
        let mut changed = expected.clone();
        let temperature = &mut changed["hourly"]["entries"][10]["temperature_c"];
        *temperature = json!(temperature.as_f64().unwrap() + 0.1);
        let mut out = Vec::new();
        differences(&changed, &expected, "$", &mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(
            out[0].starts_with("$.hourly.entries[10].temperature_c"),
            "{out:?}"
        );
    }

    // While the guard of a folder lives, this thread can neither make a new
    // file in it, rename a file into it nor remove a file from it, as a
    // user and as root. Once the guard ends, the folder has mode 0700 again
    // and takes all three.
    #[test]
    fn a_read_only_folder_refuses_every_write_until_its_guard_ends() {
        let folder = scratch("read-only-guard");
        let outside = scratch("read-only-guard-outside");
        std::fs::write(folder.join("kept"), b"kept").unwrap();
        std::fs::write(outside.join("moved"), b"moved").unwrap();
        let writes = || {
            [
                std::fs::write(folder.join("new"), b"new"),
                std::fs::rename(outside.join("moved"), folder.join("moved")),
                std::fs::remove_file(folder.join("kept")),
            ]
        };

        {
            let _read_only = ReadOnlyFolder::new(&folder);
            for (index, write) in writes().into_iter().enumerate() {
                let error = write.expect_err(&format!("write {index} was made"));
                assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
            }
        }

        assert_eq!(mode(&folder), 0o700);
        for (index, write) in writes().into_iter().enumerate() {
            write.unwrap_or_else(|error| panic!("write {index}: {error}"));
        }
        assert_eq!(names_in(&folder), ["moved", "new"]);
    }
}
