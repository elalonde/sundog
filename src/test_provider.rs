//! A second provider, used by the tests only, that shows the cache, the
//! refresh and the view work for any provider through the provider
//! interface alone.
//!
//! It has two kinds of answer of its own, `hourly` and `outlook`, with
//! lifetimes unlike those of the real service, and it keeps both on disk.
//! Its URLs carry no place: the place goes in a header, so that an answer
//! kept for one place would be served for another if the cache ever mixed
//! them up. An `outlook` answer may ask for the `hourly` answer to be
//! dropped, which the provider passes on to the cache.
//!
//! Made with `with_warnings`, it also gives alerts, from answers of a third
//! kind, `warnings`, which are kept and written to disk like the others.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::cache::{Event, MemoryCache, Moment, Use};
use crate::http::{Response, Transport, TransportError};
use crate::provider::alerts::{Alert, Level};
use crate::provider::{
    AlertList, AlertProvider, Answer, Condition, Current, Daily, Forecast, Place, Provider,
    ProviderError, Providers, Series, Source, UnlessAbandoned,
};
use crate::time::{Time, parse_iso};
use std::sync::atomic::AtomicBool;

pub const HOURLY_URL: &str = "https://almanac.test/hourly";
pub const OUTLOOK_URL: &str = "https://almanac.test/outlook";
pub const WARNINGS_URL: &str = "https://almanac.test/warnings";

/// How long each kind stays fresh, in seconds. None of them is the
/// lifetime that the real service gives its alert answers, so that a
/// cache that put its own lifetime on alert answers would show.
pub const HOURLY_LIFETIME: i64 = 120;
pub const OUTLOOK_LIFETIME: i64 = 7200;
pub const WARNINGS_LIFETIME: i64 = 600;

/// The word in an `outlook` body that asks for the `hourly` answer to be
/// dropped.
const FORGET_HOURLY: &str = "forget-hourly";

/// The test provider. Its bodies are plain text: `hourly` is a temperature
/// in °C and a condition name, such as `21.5 rain`; `outlook` is a
/// temperature, optionally followed by `forget-hourly`.
pub struct Almanac {
    transport: Arc<dyn Transport>,
    /// Whether the provider gives alerts.
    warnings: bool,
}

impl Almanac {
    /// The provider with no alerts.
    pub fn new(transport: Arc<dyn Transport>) -> Almanac {
        Almanac {
            transport,
            warnings: false,
        }
    }

    /// The provider that also gives alerts. A `warnings` body has one line
    /// per alert: its ID, its level and the end of its event, such as
    /// `gale severe 2027-01-15T12:00:00Z`; an empty body has no alert.
    pub fn with_warnings(transport: Arc<dyn Transport>) -> Almanac {
        Almanac {
            transport,
            warnings: true,
        }
    }

    /// The answer of one kind: the kept one while it is fresh, else a new
    /// one, which goes to the cache with the kind's lifetime and to disk
    /// when its body reads as its kind. Says whether the answer is new.
    fn answer(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
        (kind, url, lifetime): (&str, &str, i64),
    ) -> Result<(Answer, bool), ProviderError> {
        if let Use::Kept(answer) = cache.use_of(url, Moment::Job(now)) {
            return Ok((answer, false));
        }
        let asked = self.ask(place, cache, abandoned, (kind, url, lifetime));
        if asked.is_err() {
            cache.step(Event::AnswerNotKept);
        }
        asked.map(|answer| (answer, true))
    }

    fn ask(
        &self,
        place: &Place,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
        (kind, url, lifetime): (&str, &str, i64),
    ) -> Result<Answer, ProviderError> {
        // The test provider sends nothing for an abandoned job either, so
        // that tests of the refresh over it see the requests the applet
        // would send.
        let response = UnlessAbandoned::new(self.transport.as_ref(), abandoned)
            .get(url, &[("x-place", &place.text)])
            .map_err(|_| ProviderError::Network)?;
        if response.status != 200 {
            return Err(ProviderError::Service {
                status: response.status,
                wait_seconds: None,
            });
        }
        // A body that does not read is not kept, so that it cannot replace
        // the answer that a failed round is still shown from.
        if !self.reads_as(kind, &response.body) {
            return Err(unreadable(kind));
        }
        let answer = cache.add(url, kind, &response, lifetime);
        cache.keep_on_disk(url);
        Ok(answer)
    }
}

/// The error of an answer whose body does not read as its kind.
fn unreadable(kind: &str) -> ProviderError {
    let what = if kind == WARNINGS_KIND {
        WARNINGS_KIND
    } else {
        "body"
    };
    ProviderError::Data(format!("unreadable {what}"))
}

/// The kept answer of `url` at start, whatever its age.
fn at_start(cache: &MemoryCache, url: &str) -> Option<Answer> {
    match cache.use_of(url, Moment::Start) {
        Use::Kept(answer) => Some(answer),
        Use::Ask | Use::Missing => None,
    }
}

/// The names of the three kinds of answer, which the cache folder also
/// uses in the names of their files.
const HOURLY_KIND: &str = "hourly";
const OUTLOOK_KIND: &str = "outlook";
const WARNINGS_KIND: &str = "warnings";

const HOURLY: (&str, &str, i64) = (HOURLY_KIND, HOURLY_URL, HOURLY_LIFETIME);
const OUTLOOK: (&str, &str, i64) = (OUTLOOK_KIND, OUTLOOK_URL, OUTLOOK_LIFETIME);
const WARNINGS: (&str, &str, i64) = (WARNINGS_KIND, WARNINGS_URL, WARNINGS_LIFETIME);

/// The alert list of a `warnings` answer, when every line reads.
fn read_warnings(answer: &Answer) -> Option<AlertList> {
    let text = std::str::from_utf8(&answer.body).ok()?;
    let alerts = text
        .lines()
        .map(|line| {
            let mut words = line.split(' ');
            let id = words.next()?.to_owned();
            let level = Level::from_name(words.next()?)?;
            let end = parse_iso(words.next()?)?.time;
            words.next().is_none().then_some(Alert {
                title: id.clone(),
                id,
                level,
                start: None,
                end: Some(end),
                expires: None,
                sent: None,
                headline: None,
                what: None,
                description: Vec::new(),
                instruction: Vec::new(),
                area: None,
                sender: None,
            })
        })
        .collect::<Option<Vec<Alert>>>()?;
    Some(AlertList {
        fetched_at: answer.fetched_at,
        fresh_until: answer.fresh_until,
        source: "Almanac",
        alerts,
    })
}

fn read_hourly(body: &[u8]) -> Option<(f64, Condition)> {
    let text = std::str::from_utf8(body).ok()?;
    let mut words = text.split(' ');
    let celsius = words.next()?.parse().ok()?;
    let name = words.next()?;
    let condition = Condition::ALL.into_iter().find(|c| c.name() == name)?;
    words.next().is_none().then_some((celsius, condition))
}

/// Whether the outlook reads, and whether it asks to drop `hourly`.
fn read_outlook(body: &[u8]) -> Option<bool> {
    let text = std::str::from_utf8(body).ok()?;
    let mut words = text.split(' ');
    words.next()?.parse::<f64>().ok()?;
    match (words.next(), words.next()) {
        (None, _) => Some(false),
        (Some(FORGET_HOURLY), None) => Some(true),
        _ => None,
    }
}

fn model(now: Time, hourly: &Answer, outlook: &Answer) -> Option<Forecast> {
    let (celsius, condition) = read_hourly(&hourly.body)?;
    read_outlook(&outlook.body)?;
    Some(Forecast {
        now,
        time_zone: None,
        nearby: Some("Testville".to_owned()),
        current: Some(Current {
            source: Source::Forecast,
            station: None,
            time: hourly.fetched_at,
            fetched_at: hourly.fetched_at,
            fresh_until: hourly.fresh_until,
            is_day: true,
            condition,
            condition_text: None,
            temperature_c: Some(celsius),
            feels_like_c: None,
            wind_speed_kmh: None,
            wind_direction_deg: None,
            wind_gust_kmh: None,
            humidity_pct: None,
            precip_chance_pct: None,
            snow_mm: None,
        }),
        hourly: Series {
            issued_at: None,
            fetched_at: hourly.fetched_at,
            fresh_until: hourly.fresh_until,
            entries: Vec::new(),
        },
        daily: Daily {
            issued_at: None,
            fetched_at: outlook.fetched_at,
            fresh_until: outlook.fresh_until,
            entries: Vec::new(),
            periods: Vec::new(),
        },
    })
}

impl Provider for Almanac {
    fn identity(&self) -> &'static str {
        "almanac"
    }

    fn kinds(&self) -> &'static [&'static str] {
        &[HOURLY_KIND, OUTLOOK_KIND, WARNINGS_KIND]
    }

    fn source(&self) -> crate::about::Source {
        crate::about::TEST_SOURCE
    }

    fn fetch(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
    ) -> Result<Forecast, ProviderError> {
        let (hourly, _) = self.answer(place, now, cache, abandoned, HOURLY)?;
        let (outlook, new) = self.answer(place, now, cache, abandoned, OUTLOOK)?;
        // The request to drop is acted on when the outlook arrives, not
        // again at each round that reuses it.
        if read_outlook(&outlook.body).ok_or_else(|| unreadable(OUTLOOK_KIND))? && new {
            cache.drop_kind(HOURLY_KIND);
        }
        model(now, &hourly, &outlook).ok_or_else(|| unreadable(HOURLY_KIND))
    }

    fn reads_as(&self, kind: &str, body: &[u8]) -> bool {
        let as_answer = || Answer {
            body: body.to_vec(),
            fetched_at: Time::from_unix(0),
            fresh_until: Time::from_unix(0),
        };
        match kind {
            HOURLY_KIND => read_hourly(body).is_some(),
            OUTLOOK_KIND => read_outlook(body).is_some(),
            WARNINGS_KIND => self.warnings && read_warnings(&as_answer()).is_some(),
            _ => false,
        }
    }

    fn cached_model(&self, _place: &Place, now: Time, cache: &mut MemoryCache) -> Option<Forecast> {
        let hourly = at_start(cache, HOURLY_URL)?;
        let outlook = at_start(cache, OUTLOOK_URL)?;
        model(now, &hourly, &outlook)
    }

    fn alerts(&self) -> Option<&dyn AlertProvider> {
        if self.warnings { Some(self) } else { None }
    }
}

impl AlertProvider for Almanac {
    fn alert_kind(&self) -> &'static str {
        WARNINGS.0
    }

    fn fetch_alerts(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
    ) -> Result<AlertList, ProviderError> {
        let (answer, _) = self.answer(place, now, cache, abandoned, WARNINGS)?;
        read_warnings(&answer).ok_or_else(|| unreadable(WARNINGS_KIND))
    }

    fn cached_alerts(&self, _place: &Place, cache: &MemoryCache) -> Option<AlertList> {
        read_warnings(&at_start(cache, WARNINGS_URL)?)
    }
}

/// A transport that answers each URL for each place with the body that the
/// test set, stamped with the test's clock, and keeps every request.
pub struct Canned {
    clock: Mutex<Time>,
    bodies: Mutex<BTreeMap<(String, String), String>>,
    asked: Mutex<Vec<(String, String)>>,
}

impl Canned {
    pub fn new() -> Arc<Canned> {
        Arc::new(Canned {
            clock: Mutex::new(Time::from_unix(0)),
            bodies: Mutex::new(BTreeMap::new()),
            asked: Mutex::new(Vec::new()),
        })
    }

    /// Sets the body that answers `url` for the place `place`.
    pub fn answer(&self, url: &str, place: &str, body: &str) {
        self.bodies
            .lock()
            .unwrap()
            .insert((url.to_owned(), place.to_owned()), body.to_owned());
    }

    /// Sets the forecast that most tests read for the place `place`: an
    /// hourly answer of 21.5 °C and rain, and an outlook that keeps it.
    pub fn answer_forecast(&self, place: &str) {
        self.answer(HOURLY_URL, place, "21.5 rain");
        self.answer(OUTLOOK_URL, place, "28.0");
    }

    /// Sets the time at which the next answers arrive.
    pub fn set_clock(&self, now: Time) {
        *self.clock.lock().unwrap() = now;
    }

    /// Every request so far as (URL, place), in order.
    pub fn asked(&self) -> Vec<(String, String)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Transport for Canned {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        let place = headers
            .iter()
            .find(|(name, _)| *name == "x-place")
            .map_or("", |(_, value)| value)
            .to_owned();
        let key = (url.to_owned(), place);
        self.asked.lock().unwrap().push(key.clone());
        let body = self.bodies.lock().unwrap().get(&key).cloned();
        let body = body.ok_or_else(|| TransportError::Network("no answer set".to_owned()))?;
        Ok(Response {
            status: 200,
            headers: Vec::new(),
            body: body.into_bytes(),
            received_at: *self.clock.lock().unwrap(),
        })
    }
}

/// A transport whose requests never end, like a connection that hangs.
pub struct Silent;

impl Transport for Silent {
    fn get(&self, _url: &str, _headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        loop {
            std::thread::park();
        }
    }
}

/// A transport that tells the test of each request the moment it starts,
/// then holds it until the test opens the gate, and ends it as a lost
/// connection. A test that must make no request while a call runs hears
/// of one at once, without timing the call: a call that waits for the
/// answer cannot return while the gate is shut. Clones share one gate.
#[derive(Clone)]
pub struct Gate(Arc<GateState>);

struct GateState {
    tell: Box<dyn Fn(&str) + Send + Sync>,
    open: Mutex<bool>,
    opened: std::sync::Condvar,
}

impl Gate {
    /// A shut gate that hands the URL of each request to `tell`.
    pub fn new(tell: impl Fn(&str) + Send + Sync + 'static) -> Gate {
        Gate(Arc::new(GateState {
            tell: Box::new(tell),
            open: Mutex::new(false),
            opened: std::sync::Condvar::new(),
        }))
    }

    /// Lets every held request, and every later one, end at once.
    pub fn open(&self) {
        *self.0.open.lock().unwrap() = true;
        self.0.opened.notify_all();
    }
}

impl Transport for Gate {
    fn get(&self, url: &str, _headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        (self.0.tell)(url);
        let open = self.0.open.lock().unwrap();
        let _open = self.0.opened.wait_while(open, |open| !*open).unwrap();
        Err(TransportError::Network(
            "the gate held the request".to_owned(),
        ))
    }
}

/// The providers of the applet over transports that answer nothing, so
/// that no test reaches the network.
pub fn silent_providers() -> Providers {
    Providers::over(Box::new(Silent), Box::new(Silent))
}

#[path = "test_provider_tests.rs"]
mod tests;
