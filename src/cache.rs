//! The answers of the current place, kept in memory.
//!
//! The cache keeps the last successful answer of each URL that a provider
//! asked for, so that a round does not ask again for what is still fresh,
//! and so that the last data can still be shown after a round fails. The
//! provider decides an answer's kind and how long it stays fresh; the cache
//! reads no header, and treats a kind as an opaque text, so that a new
//! provider with kinds of its own needs no change here.
//!
//! The cache is one state, changed only by `step`: either it is bound to
//! no place and holds nothing, or it is bound to one place and holds, for
//! each URL, the answer with whether it arrived in the job that runs, and
//! for each kind at most one change that the disk still owes. Keeping these
//! together means that an answer can never be kept without a place, and
//! that a kind that was dropped leaves no write of it behind.

use crate::http::Response;
use crate::provider::Answer;
use crate::time::Time;
use std::collections::BTreeMap;

/// An answer stays fresh for at least this long, whatever lifetime its
/// provider gives it, so that the applet never asks for the same URL twice
/// within a minute.
const MIN_FRESH_SECONDS: i64 = 60;

/// An answer stamped later than this after now arrived while the clock was
/// ahead. Its stamps say nothing about its age once the clock is set back,
/// so it is not trusted to be fresh in memory, and a cache file of such an
/// answer is not read at start. Five minutes leaves room for the small
/// step of a time sync, which must not make the applet ask again.
pub const MAX_AHEAD_SECONDS: i64 = 5 * 60;

/// The first moment at which an answer that arrived at `fetched_at` is no
/// longer fresh, given the lifetime in seconds that its provider gave it.
/// The kept answer and the answer handed back to the provider both take
/// the moment from here, so that the two cannot disagree about one answer.
fn fresh_until(fetched_at: Time, lifetime: i64) -> Time {
    fetched_at.plus(lifetime.max(MIN_FRESH_SECONDS))
}

/// One kept answer. Providers keep only answers of status 200, so the
/// answer holds no status, and no headers, which nothing reads once the
/// provider has taken its lifetime from them.
#[derive(Clone, Debug, PartialEq)]
pub struct Cached {
    pub url: String,
    /// The provider's name for what the answer holds.
    pub kind: String,
    pub body: Vec<u8>,
    pub fetched_at: Time,
    /// The first moment at which the answer is no longer fresh.
    pub fresh_until: Time,
}

impl Cached {
    /// Whether the answer may still be used without asking its URL again.
    pub fn is_fresh(&self, now: Time) -> bool {
        now < self.fresh_until
    }

    /// The answer as a provider reads it. Providers get it only through
    /// `MemoryCache::use_of`, so that each decides the same way whether a
    /// kept answer serves.
    fn answer(&self) -> Answer {
        Answer {
            body: self.body.clone(),
            fetched_at: self.fetched_at,
            fresh_until: self.fresh_until,
        }
    }
}

/// A change that the disk copy of the cache still has to take, once the
/// job that made it has ended.
#[derive(Clone, Debug, PartialEq)]
pub enum DiskChange {
    /// Write this answer as the one of its kind.
    Write(Cached),
    /// Remove the file of this kind.
    Remove(String),
}

/// The changes that the end of a job's requests hands to the disk, with
/// the place that the answers describe, which goes into each file.
#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    pub place: String,
    pub changes: Vec<DiskChange>,
}

/// Whether a kept answer is already on the disk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Standing {
    /// Read from a file at start, or arrived in an earlier job.
    Settled,
    /// Arrived in the job that runs; it reaches the disk only when its
    /// kind is marked for it.
    New,
}

/// One URL's kept answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub answer: Cached,
    pub standing: Standing,
}

impl Entry {
    /// Whether the answer spares its request in a job at `now`. Without
    /// the check of `fetched_at`, an answer that arrived while the clock
    /// was ahead would stay fresh after the clock is set back, for as long
    /// as its lifetime, and the rounds would ask nothing for that time. An
    /// answer of the job that runs arrived moments ago, so a clock set back
    /// during the job does not make the job ask the same URL twice.
    fn serves_in_job(&self, now: Time) -> bool {
        let ahead = self.answer.fetched_at.seconds_since(now) > MAX_AHEAD_SECONDS;
        self.answer.is_fresh(now) && (self.standing == Standing::New || !ahead)
    }
}

/// What the disk owes the file of one kind at the end of the job.
#[derive(Clone, Debug, PartialEq)]
pub enum Owed {
    /// Write the answer that this URL holds at that moment.
    Write(String),
    Remove,
}

/// The answers of one place, by URL, and what the disk owes each kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bound {
    place: String,
    entries: BTreeMap<String, Entry>,
    owed: BTreeMap<String, Owed>,
}

/// The memory cache. An answer that is no longer fresh is kept until a
/// new answer of its URL replaces it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum MemoryCache {
    /// No place is named yet, so no answer can be kept.
    #[default]
    Unbound,
    Bound(Bound),
}

/// What happens to the cache.
#[derive(Clone, Debug)]
pub enum Event<'a> {
    /// A job, or the read of the files at start, names the place it is
    /// for. Another place than the bound one drops every answer and every
    /// owed change, since none of them describes the new place.
    PlaceNamed(&'a str),
    /// The read at start found a usable file of this place.
    FileLoaded { place: &'a str, answer: Cached },
    /// A successful answer that reads as its kind, fresh from its arrival
    /// for `lifetime` seconds, but for at least a minute.
    AnswerKept {
        url: &'a str,
        kind: &'a str,
        response: &'a Response,
        lifetime: i64,
    },
    /// An answer of a URL that is not kept: an error, a body that does not
    /// read, or no answer at all. The answer kept before stays, so the
    /// event needs no URL.
    AnswerNotKept,
    /// The provider chose the answer of this URL as the one of its kind
    /// that goes to disk.
    Marked(&'a str),
    /// The provider drops every answer of a kind, in memory and on disk.
    KindDropped(&'a str),
    /// The requests of a job have ended, however they ended.
    RequestsEnded,
    /// The refresh puts a new cache in place of this one.
    Emptied,
}

/// When a kept answer is asked for.
#[derive(Clone, Copy, Debug)]
pub enum Moment {
    /// During the requests of a job at this time: only a fresh answer
    /// spares the request.
    Job(Time),
    /// At start, before any request: a kept answer serves whatever its
    /// age, since there is nothing newer yet.
    Start,
}

/// What a provider does for one URL.
#[derive(Clone, Debug)]
pub enum Use {
    /// Use this kept answer, with no request.
    Kept(Answer),
    /// Ask the URL; a kept answer stays until a new one replaces it.
    Ask,
    /// Nothing is kept and nothing may be asked.
    Missing,
}

/// The transition function of the cache: the next state, and the journal
/// for the disk when the requests of a job end.
pub fn transition(state: MemoryCache, event: Event<'_>) -> (MemoryCache, Option<Journal>) {
    let named = |place: &str| Bound {
        place: place.to_owned(),
        ..Bound::default()
    };
    let mut b = match (state, &event) {
        (_, Event::Emptied) => return (MemoryCache::Unbound, None),
        (MemoryCache::Unbound, Event::PlaceNamed(place)) => {
            return (MemoryCache::Bound(named(place)), None);
        }
        // With no place, nothing can be kept, marked or written: an
        // answer kept now could later be read as one of a place it does
        // not describe.
        (MemoryCache::Unbound, _) => return (MemoryCache::Unbound, None),
        (MemoryCache::Bound(b), _) => b,
    };
    let mut journal = None;
    match event {
        Event::PlaceNamed(place) => {
            if b.place != place {
                b = named(place);
            }
        }
        Event::FileLoaded { place, answer } => {
            // A file of another place does not describe this one, and a
            // file is older than an answer that arrived in this job.
            let newer = b.entries.get(&answer.url).map(|e| e.standing) == Some(Standing::New);
            if place == b.place && !newer {
                let entry = Entry {
                    answer,
                    standing: Standing::Settled,
                };
                b.entries.insert(entry.answer.url.clone(), entry);
            }
        }
        Event::AnswerKept {
            url,
            kind,
            response,
            lifetime,
        } => {
            let fetched_at = response.received_at;
            let answer = Cached {
                url: url.to_owned(),
                kind: kind.to_owned(),
                body: response.body.clone(),
                fetched_at,
                fresh_until: fresh_until(fetched_at, lifetime),
            };
            let entry = Entry {
                answer,
                standing: Standing::New,
            };
            b.entries.insert(url.to_owned(), entry);
        }
        Event::AnswerNotKept => {}
        Event::Marked(url) => {
            // An answer that is already on the disk, or that is no longer
            // kept, owes the disk nothing.
            if let Some(entry) = b.entries.get(url)
                && entry.standing == Standing::New
            {
                b.owed
                    .insert(entry.answer.kind.clone(), Owed::Write(url.to_owned()));
            }
        }
        Event::KindDropped(kind) => {
            b.entries.retain(|_, entry| entry.answer.kind != kind);
            b.owed.insert(kind.to_owned(), Owed::Remove);
        }
        Event::RequestsEnded => {
            let owed = std::mem::take(&mut b.owed);
            let changes = owed
                .into_iter()
                .filter_map(|(kind, owed)| match owed {
                    // The answer as it is now, so that an answer kept again
                    // after its mark is the one written.
                    Owed::Write(url) => b
                        .entries
                        .get(&url)
                        .map(|entry| DiskChange::Write(entry.answer.clone())),
                    Owed::Remove => Some(DiskChange::Remove(kind)),
                })
                .collect();
            // A change that the disk then fails to make is not owed again:
            // the next answer of its kind that is marked writes the file.
            for entry in b.entries.values_mut() {
                entry.standing = Standing::Settled;
            }
            journal = Some(Journal {
                place: b.place.clone(),
                changes,
            });
        }
        // Taken before the match: it gives Unbound from any state.
        Event::Emptied => {}
    }
    (MemoryCache::Bound(b), journal)
}

impl MemoryCache {
    /// A cache bound to no place, as at start.
    pub fn new() -> MemoryCache {
        MemoryCache::Unbound
    }

    /// Changes the cache by one event, through `transition`.
    pub fn step(&mut self, event: Event<'_>) -> Option<Journal> {
        let (next, journal) = transition(std::mem::take(self), event);
        *self = next;
        journal
    }

    /// The place the cache is bound to, if any.
    #[cfg(test)]
    pub fn place(&self) -> Option<&str> {
        match self {
            MemoryCache::Unbound => None,
            MemoryCache::Bound(b) => Some(&b.place),
        }
    }

    /// The kept answer of a URL, fresh or not, for the tests that look at
    /// what a round kept. The applet asks `use_of` instead, which holds
    /// the rule of freshness.
    #[cfg(test)]
    pub fn get(&self, url: &str) -> Option<&Cached> {
        self.entry(url).map(|entry| &entry.answer)
    }

    /// The entry of a URL, with its answer fresh or not.
    fn entry(&self, url: &str) -> Option<&Entry> {
        match self {
            MemoryCache::Unbound => None,
            MemoryCache::Bound(b) => b.entries.get(url),
        }
    }

    /// Whether a kept answer of `url` serves at `moment`, or the URL must
    /// be asked. Every provider decides this here, so that none keeps a
    /// rule of its own about freshness.
    pub fn use_of(&self, url: &str, moment: Moment) -> Use {
        match (self.entry(url), moment) {
            (None, Moment::Start) => Use::Missing,
            (None, Moment::Job(_)) => Use::Ask,
            (Some(kept), Moment::Start) => Use::Kept(kept.answer.answer()),
            (Some(kept), Moment::Job(now)) if kept.serves_in_job(now) => {
                Use::Kept(kept.answer.answer())
            }
            (Some(_), Moment::Job(_)) => Use::Ask,
        }
    }

    /// Names the place that the next requests are for.
    pub fn set_place(&mut self, place: &str) {
        self.step(Event::PlaceNamed(place));
    }

    /// Keeps a successful answer of `url`, and gives it as the provider
    /// reads it. In a cache bound to no place nothing is kept, but the
    /// answer is still given.
    pub fn add(&mut self, url: &str, kind: &str, response: &Response, lifetime: i64) -> Answer {
        let event = Event::AnswerKept {
            url,
            kind,
            response,
            lifetime,
        };
        self.step(event);
        let fetched_at = response.received_at;
        Answer {
            body: response.body.clone(),
            fetched_at,
            fresh_until: fresh_until(fetched_at, lifetime),
        }
    }

    /// Marks the answer of `url` as the one of its kind that goes to disk.
    pub fn keep_on_disk(&mut self, url: &str) {
        self.step(Event::Marked(url));
    }

    /// Drops every answer of one kind, in memory and on disk, so that the
    /// next round asks for it again.
    pub fn drop_kind(&mut self, kind: &str) {
        self.step(Event::KindDropped(kind));
    }

    /// Ends the requests of a job, and gives what the disk owes for them.
    pub fn end_requests(&mut self) -> Option<Journal> {
        self.step(Event::RequestsEnded)
    }

    /// The changes that `end_requests` gives, without their place, for
    /// tests that look at the changes alone.
    #[cfg(test)]
    pub fn take_disk_changes(&mut self) -> Vec<DiskChange> {
        self.end_requests()
            .map(|journal| journal.changes)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-24T01:32:25Z, the time of the Denver answers.
    const AT: Time = Time::from_unix(1_795_483_945);
    const P: &str = "39.74,-104.99";
    const Q: &str = "39.25,-106.29";
    /// Two URLs of the kind `first` and one of the kind `second`.
    const A: &str = "https://example.test/a";
    const B: &str = "https://example.test/b";
    const C: &str = "https://example.test/c";

    fn kind_of(url: &str) -> &'static str {
        if url == C { "second" } else { "first" }
    }

    /// The cache reads neither the headers nor the body of an answer, so
    /// these answers have a body of a few bytes that names them and no
    /// header.
    fn response(body: &str, at: Time) -> Response {
        Response {
            status: 200,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
            received_at: at,
        }
    }

    fn keep(cache: &mut MemoryCache, url: &str, body: &str) {
        cache.add(url, kind_of(url), &response(body, AT), 600);
    }

    fn file(url: &str, body: &str) -> Cached {
        Cached {
            url: url.to_owned(),
            kind: kind_of(url).to_owned(),
            body: body.as_bytes().to_vec(),
            fetched_at: AT,
            fresh_until: AT.plus(3600),
        }
    }

    fn load(cache: &mut MemoryCache, place: &str, url: &str, body: &str) {
        let answer = file(url, body);
        cache.step(Event::FileLoaded { place, answer });
    }

    fn bound_to(place: &str) -> MemoryCache {
        let mut cache = MemoryCache::new();
        cache.set_place(place);
        cache
    }

    fn standing(cache: &MemoryCache, url: &str) -> Option<Standing> {
        match cache {
            MemoryCache::Unbound => None,
            MemoryCache::Bound(b) => b.entries.get(url).map(|e| e.standing),
        }
    }

    fn owed(cache: &MemoryCache, kind: &str) -> Option<Owed> {
        match cache {
            MemoryCache::Unbound => None,
            MemoryCache::Bound(b) => b.owed.get(kind).cloned(),
        }
    }

    fn body(cache: &MemoryCache, url: &str) -> String {
        String::from_utf8(cache.get(url).unwrap().body.clone()).unwrap()
    }

    /// The changes of a journal in a form easy to compare: `write <body>`
    /// or `remove <kind>`.
    fn shown(journal: &Journal) -> Vec<String> {
        let mut shown: Vec<String> = journal
            .changes
            .iter()
            .map(|change| match change {
                DiskChange::Write(c) => format!("write {}", String::from_utf8_lossy(&c.body)),
                DiskChange::Remove(kind) => format!("remove {kind}"),
            })
            .collect();
        shown.sort();
        shown
    }

    // A new cache is bound to no place. Naming a place binds it, naming it
    // again keeps its answers, and naming another place drops every answer
    // and every owed change without handing anything to the disk.
    #[test]
    fn naming_a_place_binds_the_cache_and_another_place_starts_it_again() {
        let mut cache = MemoryCache::new();
        assert_eq!(cache, MemoryCache::Unbound);
        assert_eq!(cache.step(Event::PlaceNamed(P)), None);
        assert_eq!(cache.place(), Some(P));

        keep(&mut cache, A, "a1");
        cache.keep_on_disk(A);
        assert_eq!(cache.step(Event::PlaceNamed(P)), None);
        assert_eq!(standing(&cache, A), Some(Standing::New));
        assert_eq!(owed(&cache, "first"), Some(Owed::Write(A.to_owned())));

        assert_eq!(cache.step(Event::PlaceNamed(Q)), None);
        assert_eq!(cache.place(), Some(Q));
        assert!(cache.get(A).is_none());
        assert_eq!(owed(&cache, "first"), None);
        assert_eq!(cache.end_requests().unwrap().changes, []);
    }

    // A file of the bound place is kept as an answer already on the disk,
    // over nothing or over another file; over an answer of the job that
    // runs it is not kept. A file of another place is never kept.
    #[test]
    fn a_file_is_kept_only_for_the_bound_place_and_never_over_a_new_answer() {
        let mut cache = bound_to(P);
        load(&mut cache, P, A, "file a");
        assert_eq!(standing(&cache, A), Some(Standing::Settled));
        assert_eq!(cache.get(A), Some(&file(A, "file a")));
        load(&mut cache, P, A, "file a again");
        assert_eq!(body(&cache, A), "file a again");

        keep(&mut cache, B, "job b");
        load(&mut cache, P, B, "file b");
        assert_eq!(body(&cache, B), "job b");
        assert_eq!(standing(&cache, B), Some(Standing::New));

        let before = cache.clone();
        load(&mut cache, Q, C, "file c of another place");
        assert_eq!(cache, before);
    }

    // An answer kept in a bound cache is new, fresh for its lifetime from
    // its arrival but for at least a minute, whatever its URL held before;
    // a write already owed for its URL stays owed.
    #[test]
    fn a_kept_answer_is_new_and_fresh_for_its_lifetime_but_at_least_a_minute() {
        let mut cache = bound_to(P);
        load(&mut cache, P, A, "file a");
        cache.add(A, "first", &response("a1", AT), 136);
        let kept = cache.get(A).unwrap();
        assert_eq!(standing(&cache, A), Some(Standing::New));
        assert_eq!((kept.fetched_at, kept.fresh_until), (AT, AT.plus(136)));
        assert!(kept.is_fresh(AT.plus(135)));
        assert!(!kept.is_fresh(AT.plus(136)));

        cache.keep_on_disk(A);
        for lifetime in [0, 59] {
            cache.add(A, "first", &response("a2", AT), lifetime);
            assert_eq!(cache.get(A).unwrap().fresh_until, AT.plus(60));
        }
        assert_eq!(owed(&cache, "first"), Some(Owed::Write(A.to_owned())));
    }

    // A mark of a new answer makes its kind owe the write of its URL, in
    // place of what the kind owed; a mark of an answer already on the disk,
    // or of a URL with no answer, changes nothing.
    #[test]
    fn a_mark_owes_a_write_only_for_a_new_answer() {
        let mut cache = bound_to(P);
        load(&mut cache, P, A, "file a");
        keep(&mut cache, B, "b1");
        cache.drop_kind("second");
        cache.keep_on_disk(B);
        assert_eq!(owed(&cache, "first"), Some(Owed::Write(B.to_owned())));

        let before = cache.clone();
        cache.keep_on_disk(A);
        cache.keep_on_disk(C);
        assert_eq!(cache, before);
    }

    // Dropping a kind drops every answer of that kind, and its kind then
    // owes the removal of its file, in place of a write it owed.
    #[test]
    fn dropping_a_kind_drops_its_answers_and_owes_the_removal_of_its_file() {
        let mut cache = bound_to(P);
        keep(&mut cache, A, "a1");
        load(&mut cache, P, B, "file b");
        keep(&mut cache, C, "c1");
        cache.keep_on_disk(A);
        cache.drop_kind("first");
        assert!(cache.get(A).is_none() && cache.get(B).is_none());
        assert_eq!(body(&cache, C), "c1");
        assert_eq!(owed(&cache, "first"), Some(Owed::Remove));
    }

    // The end of the requests hands the disk one change for each kind that
    // owes one, with the bound place, makes every new answer settled and
    // leaves nothing owed.
    #[test]
    fn the_end_of_the_requests_hands_each_owed_change_with_the_place() {
        let mut cache = bound_to(P);
        keep(&mut cache, A, "a1");
        keep(&mut cache, C, "c1");
        cache.keep_on_disk(C);
        cache.drop_kind("first");
        let journal = cache.end_requests().unwrap();
        assert_eq!(journal.place, P);
        assert_eq!(shown(&journal), ["remove first", "write c1"]);
        assert_eq!(standing(&cache, C), Some(Standing::Settled));
        assert_eq!(owed(&cache, "first"), None);
        assert_eq!(owed(&cache, "second"), None);
    }

    // In a cache bound to no place every event but naming a place leaves it
    // as it is, with nothing for the disk; emptying gives a cache bound to
    // no place from any state, and hands nothing to the disk.
    #[test]
    fn a_cache_with_no_place_keeps_nothing_and_emptying_hands_nothing_to_the_disk() {
        let mut cache = MemoryCache::new();
        keep(&mut cache, A, "a1");
        load(&mut cache, P, A, "file a");
        cache.step(Event::AnswerNotKept);
        cache.keep_on_disk(A);
        cache.drop_kind("first");
        assert_eq!(cache.end_requests(), None);
        assert_eq!(cache, MemoryCache::Unbound);
        cache.set_place(P);
        assert!(cache.get(A).is_none());

        keep(&mut cache, A, "a1");
        cache.keep_on_disk(A);
        assert_eq!(cache.step(Event::Emptied), None);
        assert_eq!(cache, MemoryCache::Unbound);
        assert_eq!(MemoryCache::new().step(Event::Emptied), None);
    }

    // An answer that is not kept leaves every state of its URL as it was:
    // no answer, an answer from a file and a new answer, owed or not.
    #[test]
    fn an_answer_not_kept_changes_nothing() {
        let mut cache = bound_to(P);
        load(&mut cache, P, B, "file b");
        keep(&mut cache, C, "c1");
        cache.keep_on_disk(C);
        // A has no answer, B one from a file and C a new one that is owed.
        let before = cache.clone();
        assert_eq!(cache.step(Event::AnswerNotKept), None);
        assert_eq!(cache, before);
        assert_eq!(owed(&cache, "second"), Some(Owed::Write(C.to_owned())));
        let before = MemoryCache::new();
        let mut unbound = before.clone();
        assert_eq!(unbound.step(Event::AnswerNotKept), None);
        assert_eq!(unbound, before);
    }

    // A kind dropped after a mark of its URL leaves no answer of the kind,
    // and the end of the requests removes its file and writes nothing of
    // it; an answer of the kind kept and marked again after the drop is
    // written.
    #[test]
    fn a_dropped_kind_leaves_no_write_until_it_is_kept_and_marked_again() {
        let mut cache = bound_to(P);
        keep(&mut cache, A, "a1");
        cache.keep_on_disk(A);
        cache.drop_kind("first");
        assert!(cache.get(A).is_none());
        assert_eq!(shown(&cache.end_requests().unwrap()), ["remove first"]);

        cache.drop_kind("first");
        keep(&mut cache, B, "b1");
        cache.keep_on_disk(B);
        assert_eq!(shown(&cache.end_requests().unwrap()), ["write b1"]);
    }

    // Marks of an answer read from a file and of a URL with no answer give
    // no change; after the end of the requests every answer is settled, so
    // a second end and a new mark of the same answer give no change.
    #[test]
    fn an_answer_already_on_the_disk_is_not_written_again() {
        let mut cache = bound_to(P);
        load(&mut cache, P, A, "file a");
        cache.keep_on_disk(A);
        cache.keep_on_disk(B);
        assert_eq!(cache.end_requests().unwrap().changes, []);

        keep(&mut cache, C, "c1");
        cache.keep_on_disk(C);
        assert_eq!(shown(&cache.end_requests().unwrap()), ["write c1"]);
        assert_eq!(standing(&cache, C), Some(Standing::Settled));
        cache.keep_on_disk(C);
        assert_eq!(cache.end_requests().unwrap().changes, []);
    }

    // After a mark, emptying the cache or naming another place hands the
    // disk nothing, and the journal that a later end gives is that of the
    // new place, with none of the old changes.
    #[test]
    fn an_abandoned_journal_never_reaches_the_disk() {
        let mut cache = bound_to(P);
        keep(&mut cache, A, "a1");
        cache.keep_on_disk(A);
        assert_eq!(cache.step(Event::PlaceNamed(Q)), None);
        let journal = cache.end_requests().unwrap();
        assert_eq!((journal.place.as_str(), journal.changes), (Q, vec![]));

        keep(&mut cache, A, "a2");
        cache.keep_on_disk(A);
        assert_eq!(cache.step(Event::Emptied), None);
        cache.set_place(Q);
        assert_eq!(cache.end_requests().unwrap().changes, []);
    }

    // An answer kept again after its mark is the one written, not the one
    // that was marked.
    #[test]
    fn the_write_holds_the_answer_kept_last() {
        let mut cache = bound_to(P);
        keep(&mut cache, A, "a1");
        cache.keep_on_disk(A);
        keep(&mut cache, A, "a2");
        assert_eq!(shown(&cache.end_requests().unwrap()), ["write a2"]);
    }

    // The use of a kept answer: during a job, a URL with no answer and one
    // whose answer is no longer fresh are asked, and a fresh answer is
    // used; at start, before any request, a URL with no answer is missing
    // and a kept answer is used whatever its age.
    #[test]
    fn a_kept_answer_serves_while_fresh_in_a_job_and_at_any_age_at_start() {
        let mut cache = bound_to(P);
        cache.add(A, "first", &response("a1", AT), 600);
        let fresh = Moment::Job(AT.plus(599));
        let stale = Moment::Job(AT.plus(600));
        let kept = |u: Use| match u {
            Use::Kept(answer) => Some(String::from_utf8(answer.body).unwrap()),
            _ => None,
        };
        assert!(matches!(cache.use_of(B, fresh), Use::Ask));
        assert_eq!(kept(cache.use_of(A, fresh)).as_deref(), Some("a1"));
        assert!(matches!(cache.use_of(A, stale), Use::Ask));
        assert!(cache.get(A).is_some());
        assert!(matches!(cache.use_of(B, Moment::Start), Use::Missing));
        assert_eq!(kept(cache.use_of(A, Moment::Start)).as_deref(), Some("a1"));
        let answer = match cache.use_of(A, Moment::Start) {
            Use::Kept(answer) => answer,
            other => panic!("{other:?}"),
        };
        assert_eq!((answer.fetched_at, answer.fresh_until), (AT, AT.plus(600)));
    }

    // An answer read from a file, stamped 301 s after now and fresh for an
    // hour after now, arrived while the clock was ahead: in a job its URL
    // is asked, and the answer stays kept. Stamped 300 s after now, it is
    // used. An answer that arrived in the job that runs is used after the
    // clock is set back 10 minutes, so the job does not ask it twice.
    #[test]
    fn an_answer_stamped_ahead_of_now_is_asked_again_unless_it_came_in_this_job() {
        let now = AT;
        let stamped = |ahead: i64| Cached {
            fetched_at: now.plus(ahead),
            fresh_until: now.plus(3600),
            ..file(A, "ahead")
        };
        let job = Moment::Job(now);

        let mut cache = bound_to(P);
        let answer = stamped(301);
        cache.step(Event::FileLoaded { place: P, answer });
        assert_eq!(standing(&cache, A), Some(Standing::Settled));
        assert!(matches!(cache.use_of(A, job), Use::Ask));
        assert_eq!(body(&cache, A), "ahead");

        let answer = stamped(300);
        cache.step(Event::FileLoaded { place: P, answer });
        assert!(matches!(cache.use_of(A, job), Use::Kept(_)));

        let mut cache = bound_to(P);
        cache.add(A, "first", &response("new", now), 600);
        assert_eq!(standing(&cache, A), Some(Standing::New));
        let set_back = Moment::Job(now.plus(-600));
        assert!(matches!(cache.use_of(A, set_back), Use::Kept(_)));
    }
}
