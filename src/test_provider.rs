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
    ProviderError, Providers, Series, Source,
};
use crate::time::{Time, parse_iso};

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
        (kind, url, lifetime): (&str, &str, i64),
    ) -> Result<(Answer, bool), ProviderError> {
        if let Use::Kept(answer) = cache.use_of(url, Moment::Job(now)) {
            return Ok((answer, false));
        }
        let asked = self.ask(place, cache, (kind, url, lifetime));
        if asked.is_err() {
            cache.step(Event::AnswerNotKept);
        }
        asked.map(|answer| (answer, true))
    }

    fn ask(
        &self,
        place: &Place,
        cache: &mut MemoryCache,
        (kind, url, lifetime): (&str, &str, i64),
    ) -> Result<Answer, ProviderError> {
        let response = self
            .transport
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
    ) -> Result<Forecast, ProviderError> {
        let (hourly, _) = self.answer(place, now, cache, HOURLY)?;
        let (outlook, new) = self.answer(place, now, cache, OUTLOOK)?;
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
    ) -> Result<AlertList, ProviderError> {
        let (answer, _) = self.answer(place, now, cache, WARNINGS)?;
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

/// The providers of the applet over transports that answer nothing, so
/// that no test reaches the network.
pub fn silent_providers() -> Providers {
    Providers::over(Box::new(Silent), Box::new(Silent))
}

mod tests {
    use super::*;
    use crate::config::Settings;
    use crate::disk_cache::DiskCache;
    use crate::refresh::tests::{at, denver_settings as here};
    use crate::refresh::{Job, Refresh};
    use crate::testing::{names_in, scratch};
    use crate::view;
    use crate::viewed::Viewed;
    use serde_json::Value;
    use std::fs;
    use std::path::Path;

    const START: i64 = 1_800_000_000;
    const HERE: &str = "39.74,-104.99";
    const THERE: &str = "40.00,-104.99";

    fn there() -> Settings {
        Settings {
            latitude: Some(40.0),
            ..here()
        }
    }

    fn refresh(transport: &Arc<Canned>, disk: Option<&Path>) -> Refresh {
        let provider = Arc::new(Almanac::new(transport.clone()));
        Refresh::new(
            provider,
            disk.map(|f| DiskCache::new(f.to_owned(), "almanac")),
        )
    }

    /// Runs `job`, and every job that follows from it, `second` seconds
    /// after the start on both the boot clock and the wall clock.
    fn run(refresh: &mut Refresh, transport: &Canned, job: Option<Job>, second: u64) {
        let now = Time::from_unix(START + second as i64);
        transport.set_clock(now);
        let mut job = job;
        while let Some(next) = job {
            job = refresh.finished(next.run_at(now), at(second));
        }
    }

    fn shown(refresh: &Refresh, second: u64) -> view::Panel {
        view::panel(
            &refresh.view_state(),
            Time::from_unix(START + second as i64),
        )
    }

    fn fresh_until(folder: &Path, name: &str) -> String {
        let file: Value = serde_json::from_slice(&fs::read(folder.join(name)).unwrap()).unwrap();
        file["fresh_until"].as_str().unwrap().to_owned()
    }

    fn asked(urls: &[(&str, &str)]) -> Vec<(String, String)> {
        urls.iter()
            .map(|(u, p)| ((*u).to_owned(), (*p).to_owned()))
            .collect()
    }

    // A provider with two kinds of its own goes through the common code
    // unchanged. Its first round asks both kinds; each is kept in memory
    // with its own lifetime and written to disk, and the panel shows its
    // model. A round 15 min later asks only the kind that is no longer
    // fresh. After a restart the files give the model before any request.
    // When an outlook asks for it, the hourly answer is dropped from memory
    // and disk, and the next round asks for it again.
    #[test]
    fn a_second_provider_goes_through_the_cache_the_disk_the_refresh_and_the_view() {
        crate::i18n::testing::english();
        let folder = scratch("second-provider");
        let transport = Canned::new();
        transport.answer_forecast(HERE);
        let mut first = refresh(&transport, Some(&folder));
        let load = first.settings_changed(here(), at(0));
        run(&mut first, &transport, load, 0);
        assert_eq!(
            transport.asked(),
            asked(&[(HOURLY_URL, HERE), (OUTLOOK_URL, HERE)])
        );
        let model = first.model().unwrap();
        let current = model.current.as_ref().unwrap();
        assert_eq!(
            current.fresh_until,
            Time::from_unix(START + HOURLY_LIFETIME)
        );
        assert_eq!(
            model.daily.fresh_until,
            Time::from_unix(START + OUTLOOK_LIFETIME)
        );
        assert_eq!(
            names_in(&folder),
            ["almanac-hourly.json", "almanac-outlook.json"]
        );
        let hourly_until = Time::from_unix(START + HOURLY_LIFETIME).to_string();
        let outlook_until = Time::from_unix(START + OUTLOOK_LIFETIME).to_string();
        assert_eq!(fresh_until(&folder, "almanac-hourly.json"), hourly_until);
        assert_eq!(fresh_until(&folder, "almanac-outlook.json"), outlook_until);
        let panel = shown(&first, 0);
        assert_eq!(panel.icon, view::Icon::File("rain.svg"));
        assert_eq!(panel.text, "71°F");
        // The tooltip's words come from the provider-neutral model too: the
        // condition and the temperature; this provider gives no periods.
        assert_eq!(
            panel.tooltip,
            ["Testville", "Rain", "71°F", "Updated just now"]
        );

        let round = first.poll(at(900));
        assert!(round.is_some());
        run(&mut first, &transport, round, 900);
        assert_eq!(transport.asked().len(), 3);
        assert_eq!(transport.asked()[2], asked(&[(HOURLY_URL, HERE)])[0]);

        let restarted = Canned::new();
        restarted.answer(HOURLY_URL, HERE, "19.0 cloudy");
        restarted.answer(OUTLOOK_URL, HERE, "27.0 forget-hourly");
        let mut second = refresh(&restarted, Some(&folder));
        let load = second.settings_changed(here(), at(0)).unwrap();
        restarted.set_clock(Time::from_unix(START + 1200));
        let round = second.finished(load.run_at(Time::from_unix(START + 1200)), at(0));
        assert!(restarted.asked().is_empty());
        let panel = shown(&second, 1200);
        assert_eq!(panel.text, "71°F");
        assert_eq!(
            panel.tooltip,
            ["Testville", "Rain", "71°F", "Updated 5 min ago"]
        );

        // The restarted run's first round asks again only for the hourly
        // answer, whose two minutes are over; the outlook from disk is
        // still fresh, so its request to drop the hourly answer is not
        // seen until it is asked again, after its two hours.
        run(&mut second, &restarted, round, 1200);
        assert_eq!(restarted.asked(), asked(&[(HOURLY_URL, HERE)]));
        assert_eq!(shown(&second, 1200).text, "66°F");
        let round = second.poll(at(7300));
        run(&mut second, &restarted, round, 7300);
        assert_eq!(
            restarted.asked()[1..],
            asked(&[(HOURLY_URL, HERE), (OUTLOOK_URL, HERE)])
        );
        assert_eq!(names_in(&folder), ["almanac-outlook.json"]);
        // The dropped answer is gone from memory too, not from the file
        // alone, while the outlook that asked for the drop stays.
        assert!(second.kept(HOURLY_URL).is_none());
        assert!(second.kept(OUTLOOK_URL).is_some());
        let round = second.poll(at(8200));
        run(&mut second, &restarted, round, 8200);
        assert_eq!(restarted.asked()[3..], asked(&[(HOURLY_URL, HERE)]));
        assert_eq!(
            names_in(&folder),
            ["almanac-hourly.json", "almanac-outlook.json"]
        );
    }

    /// The line of the provider's row on the About page of `refresh`, with
    /// one place in the list, `second` seconds after the start.
    fn about_row(refresh: &Refresh, second: i64) -> String {
        let places = [crate::config::PlaceEntry {
            name: Some("Testville".to_owned()),
            latitude: 39.7392,
            longitude: -104.9903,
            ..Default::default()
        }];
        let view = crate::about::about_view(&crate::about::Inputs {
            version: "0.2.0",
            package: None,
            places: &places,
            new_place_source: None,
            alerts_with_other_sources: false,
            providers: refresh.providers(),
            states: refresh.source_states(),
            now: Time::from_unix(START + second),
            search: crate::about::SearchState::default(),
            search_source: crate::geocoder::geocoder().source(),
        });
        view.sources[0].state.clone()
    }

    // The applet starts again over the fresh cache files of an earlier
    // run. Its first round, 60 s after that run's answers, finds them
    // still fresh and asks nothing, so the provider has given no answer in
    // this run: its row on the About page waits for the first answer
    // instead of giving the age of the copies. A round after the hourly
    // answer is out of date asks for it, and the row then gives the age of
    // that answer, just now.
    #[test]
    fn after_a_restart_the_about_page_counts_only_answers_of_this_run() {
        crate::i18n::testing::english();
        let folder = scratch("second-provider-about-restart");
        let transport = Canned::new();
        transport.answer_forecast(HERE);
        let mut first = refresh(&transport, Some(&folder));
        let load = first.settings_changed(here(), at(0));
        run(&mut first, &transport, load, 0);
        assert_eq!(transport.asked().len(), 2);
        assert_eq!(
            about_row(&first, 0),
            "In use for Testville \u{b7} last answer just now"
        );

        let restarted = Canned::new();
        restarted.answer(HOURLY_URL, HERE, "19.0 cloudy");
        restarted.answer(OUTLOOK_URL, HERE, "27.0");
        let mut second = refresh(&restarted, Some(&folder));
        let load = second.settings_changed(here(), at(60));
        run(&mut second, &restarted, load, 60);
        assert!(restarted.asked().is_empty());
        assert_eq!(shown(&second, 60).text, "71°F");
        assert_eq!(
            about_row(&second, 60),
            "In use for Testville \u{b7} waiting for the first answer"
        );

        let round = second.poll(at(960));
        assert!(round.is_some());
        run(&mut second, &restarted, round, 960);
        assert_eq!(restarted.asked(), asked(&[(HOURLY_URL, HERE)]));
        assert_eq!(
            about_row(&second, 960),
            "In use for Testville \u{b7} last answer just now"
        );
    }

    fn with_warnings(transport: &Arc<Canned>, folder: &Path) -> Refresh {
        Refresh::new(
            Arc::new(Almanac::with_warnings(transport.clone())),
            Some(DiskCache::new(folder.to_owned(), "almanac")),
        )
    }

    /// The read alerts of `refresh` as `(id, place)` pairs.
    fn read_ids(refresh: &Refresh) -> Vec<(String, String)> {
        refresh
            .viewed()
            .entries()
            .iter()
            .map(|e| (e.id.clone(), e.place.clone()))
            .collect()
    }

    // With alerts `gale` and `frost` at here, opening the statement of the
    // gale makes it read with the place here, once; an alert that is not in
    // the list is not added. A restart whose set also holds an alert of
    // here that has gone, and one of another place, drops the first when
    // the list read from disk is held and keeps the gale and the other. A
    // later alert answer that does not read, and a change of place, leave
    // the set as it was; the empty list of the other place then drops only
    // that place's alert. Back at here, the gale is still read; an answer
    // of here with no alert drops it.
    #[test]
    fn read_alerts_change_only_by_an_opened_statement_and_a_list_of_their_place() {
        let folder = scratch("second-provider-viewed");
        let transport = Canned::new();
        transport.answer_forecast(HERE);
        transport.answer(HOURLY_URL, THERE, "20.0 rain");
        transport.answer(OUTLOOK_URL, THERE, "28.0");
        let end = Time::from_unix(START + 86400);
        let both = format!("frost minor {end}\ngale severe {end}");
        transport.answer(WARNINGS_URL, HERE, &both);
        transport.answer(WARNINGS_URL, THERE, &format!("storm severe {end}"));
        let mut refresh = with_warnings(&transport, &folder);
        refresh.start_viewed(Viewed::default());
        let load = refresh.settings_changed(here(), at(0));
        run(&mut refresh, &transport, load, 0);
        assert_eq!(alert_ids(&refresh, 0), ["gale", "frost"]);
        assert_eq!(refresh.viewed_state().change(), Some(0));

        let now = Time::from_unix(START);
        refresh.statement_opened("storm", now);
        assert_eq!(refresh.viewed_state().change(), Some(0));
        refresh.statement_opened("gale", now);
        assert_eq!(refresh.viewed_state().change(), Some(1));
        refresh.statement_opened("gale", now);
        let gale = vec![("gale".to_owned(), HERE.to_owned())];
        assert_eq!(read_ids(&refresh), gale);
        assert_eq!(refresh.viewed_state().change(), Some(1));

        let mut kept = refresh.viewed().clone();
        kept.insert("thaw", HERE);
        kept.insert("storm", THERE);
        let mut refresh = with_warnings(&transport, &folder);
        refresh.start_viewed(kept);
        let load = refresh.settings_changed(here(), at(0)).unwrap();
        let round = refresh.finished(load.run_at(Time::from_unix(START + 60)), at(0));
        let both_read = vec![
            ("gale".to_owned(), HERE.to_owned()),
            ("storm".to_owned(), THERE.to_owned()),
        ];
        assert_eq!(read_ids(&refresh), both_read);
        assert_eq!(refresh.viewed_state().change(), Some(1));
        run(&mut refresh, &transport, round, 60);

        transport.answer(WARNINGS_URL, HERE, "gale not-a-level");
        let round = refresh.poll(at(960));
        run(&mut refresh, &transport, round, 960);
        assert!(refresh.alert_error().is_some());
        assert_eq!(read_ids(&refresh), both_read);

        transport.answer(WARNINGS_URL, THERE, "");
        let job = refresh.settings_changed(there(), at(1000));
        run(&mut refresh, &transport, job, 1000);
        assert!(alert_ids(&refresh, 1000).is_empty());
        assert_eq!(read_ids(&refresh), gale);

        transport.answer(WARNINGS_URL, HERE, &both);
        let job = refresh.settings_changed(here(), at(1100));
        run(&mut refresh, &transport, job, 1100);
        assert_eq!(alert_ids(&refresh, 1100), ["gale", "frost"]);
        assert_eq!(read_ids(&refresh), gale);
        let change = refresh.viewed_state().change().unwrap();

        transport.answer(WARNINGS_URL, HERE, "");
        let round = refresh.poll(at(2000));
        run(&mut refresh, &transport, round, 2000);
        assert!(alert_ids(&refresh, 2000).is_empty());
        assert!(read_ids(&refresh).is_empty());
        assert_eq!(refresh.viewed_state().change(), Some(change + 1));
    }

    fn alert_ids(refresh: &Refresh, second: i64) -> Vec<String> {
        refresh
            .active_alerts(Time::from_unix(START + second))
            .into_iter()
            .map(|a| a.id.clone())
            .collect()
    }

    // A provider whose alerts are of a kind of its own, `warnings`, goes
    // through the common code unchanged. Its first round asks for the
    // alerts after its forecast; the alert answer is kept in memory with
    // the provider's lifetime of 10 min and written to disk, and gives its
    // alerts, the severe one first. A round within those 10 min asks no
    // alerts, one after them does. After a restart the file gives the alert
    // list before any request, and a later answer with no alert empties it.
    // A provider with no alerts gets no alert request and no alert file.
    #[test]
    fn a_provider_with_alerts_of_its_own_kind_keeps_them_and_one_without_is_never_asked() {
        let folder = scratch("second-provider-warnings");
        let transport = Canned::new();
        transport.answer_forecast(HERE);
        let gale_end = Time::from_unix(START + 7200);
        let frost_end = Time::from_unix(START + 3600);
        let warnings = format!("frost minor {frost_end}\ngale severe {gale_end}");
        transport.answer(WARNINGS_URL, HERE, &warnings);
        let every_five_minutes = Settings {
            refresh_minutes: 5,
            ..here()
        };
        let mut first = with_warnings(&transport, &folder);
        let load = first.settings_changed(every_five_minutes, at(0));
        run(&mut first, &transport, load, 0);
        assert_eq!(
            transport.asked(),
            asked(&[
                (HOURLY_URL, HERE),
                (OUTLOOK_URL, HERE),
                (WARNINGS_URL, HERE)
            ])
        );
        let kept = first.kept(WARNINGS_URL).unwrap();
        assert_eq!(kept.kind, "warnings");
        let until = Time::from_unix(START + WARNINGS_LIFETIME);
        assert_eq!(kept.fresh_until, until);
        assert_eq!(
            names_in(&folder),
            [
                "almanac-hourly.json",
                "almanac-outlook.json",
                "almanac-warnings.json"
            ]
        );
        assert_eq!(
            fresh_until(&folder, "almanac-warnings.json"),
            until.to_string()
        );
        assert_eq!(alert_ids(&first, 0), ["gale", "frost"]);
        assert_eq!(first.alerts().unwrap().fresh_until, until);

        let round = first.poll(at(300));
        run(&mut first, &transport, round, 300);
        assert_eq!(transport.asked()[3..], asked(&[(HOURLY_URL, HERE)]));
        let round = first.poll(at(600));
        run(&mut first, &transport, round, 600);
        assert_eq!(
            transport.asked()[4..],
            asked(&[(HOURLY_URL, HERE), (WARNINGS_URL, HERE)])
        );
        assert_eq!(alert_ids(&first, 3600), ["gale"]);

        let restarted = Canned::new();
        restarted.answer(HOURLY_URL, HERE, "19.0 cloudy");
        restarted.answer(OUTLOOK_URL, HERE, "27.0");
        restarted.answer(WARNINGS_URL, HERE, "");
        let mut second = with_warnings(&restarted, &folder);
        let load = second.settings_changed(here(), at(0)).unwrap();
        let round = second.finished(load.run_at(Time::from_unix(START + 700)), at(0));
        assert!(restarted.asked().is_empty());
        assert_eq!(alert_ids(&second, 700), ["gale", "frost"]);
        run(&mut second, &restarted, round, 700);
        assert!(
            !restarted
                .asked()
                .contains(&asked(&[(WARNINGS_URL, HERE)])[0])
        );
        let round = second.poll(at(1300));
        run(&mut second, &restarted, round, 1300);
        assert_eq!(
            restarted.asked().last(),
            asked(&[(WARNINGS_URL, HERE)]).last()
        );
        assert!(alert_ids(&second, 1300).is_empty());
        assert!(second.alerts().is_some());

        let plain_folder = scratch("second-provider-no-warnings");
        let plain = Canned::new();
        plain.answer_forecast(HERE);
        plain.answer(WARNINGS_URL, HERE, &warnings);
        let mut refresh = refresh(&plain, Some(&plain_folder));
        let load = refresh.settings_changed(here(), at(0));
        run(&mut refresh, &plain, load, 0);
        let round = refresh.poll(at(900));
        run(&mut refresh, &plain, round, 900);
        assert!(plain.asked().iter().all(|(url, _)| url != WARNINGS_URL));
        assert_eq!(
            names_in(&plain_folder),
            ["almanac-hourly.json", "almanac-outlook.json"]
        );
        assert!(refresh.alerts().is_none());
    }

    // With no place, no job starts for a day of ticks, no request is made
    // and the cache folder is not read: a file there that would be refused
    // is still in place. A place starts the rounds. A new unit changes the
    // text at once and starts nothing. A new place shows the waiting view,
    // starts a round at once, and that round asks both kinds again for the
    // new place although the answers of the old one are still fresh.
    #[test]
    fn a_new_place_starts_a_round_a_new_unit_only_the_view_and_no_place_nothing() {
        crate::i18n::testing::english();
        let folder = scratch("second-provider-settings");
        fs::write(folder.join("almanac-hourly.json"), "not a cache file").unwrap();
        let transport = Canned::new();
        transport.answer_forecast(HERE);
        transport.answer(HOURLY_URL, THERE, "-3.0 snow");
        transport.answer(OUTLOOK_URL, THERE, "1.0");
        let mut refresh = refresh(&transport, Some(&folder));

        assert!(
            refresh
                .settings_changed(Settings::default(), at(0))
                .is_none()
        );
        for second in (30..86_400).step_by(30) {
            assert!(refresh.tick(at(second)).is_none());
        }
        assert!(transport.asked().is_empty());
        assert_eq!(names_in(&folder), ["almanac-hourly.json"]);
        let panel = shown(&refresh, 0);
        assert_eq!(panel.tooltip, ["No place set"]);
        assert_eq!(panel.text, "--°F");

        let load = refresh.settings_changed(here(), at(86_400));
        run(&mut refresh, &transport, load, 86_400);
        assert_eq!(transport.asked().len(), 2);
        assert_eq!(shown(&refresh, 86_400).text, "71°F");

        let celsius = Settings {
            unit: crate::config::UnitSetting::Celsius,
            ..here()
        };
        assert!(refresh.settings_changed(celsius, at(86_410)).is_none());
        assert_eq!(shown(&refresh, 86_410).text, "22°C");
        assert_eq!(transport.asked().len(), 2);

        let elsewhere = Settings {
            unit: crate::config::UnitSetting::Celsius,
            ..there()
        };
        let round = refresh.settings_changed(elsewhere, at(86_420));
        assert!(round.is_some());
        assert_eq!(
            shown(&refresh, 86_420),
            view::Panel {
                icon: view::Icon::File("unknown.svg"),
                text: "--°C".to_owned(),
                mark: None,
                tooltip: vec!["Waiting for the forecast".to_owned()],
            }
        );
        run(&mut refresh, &transport, round, 86_420);
        assert_eq!(
            transport.asked()[2..],
            asked(&[(HOURLY_URL, THERE), (OUTLOOK_URL, THERE)])
        );
        assert_eq!(shown(&refresh, 86_420).text, "-3°C");

        assert!(
            refresh
                .settings_changed(Settings::default(), at(86_430))
                .is_none()
        );
        assert_eq!(shown(&refresh, 86_430).tooltip, ["No place set"]);
        for second in (86_460..172_800).step_by(30) {
            assert!(refresh.tick(at(second)).is_none());
        }
        assert_eq!(transport.asked().len(), 4);
    }

    // A round of the provider with alerts leaves a file of each of its three
    // kinds in the cache folder. The removal that a restore of the defaults
    // makes then leaves the folder empty, so that no kept answer of this
    // provider outlives a restore.
    #[test]
    fn a_restore_of_the_defaults_removes_every_file_of_the_second_provider() {
        let folder = scratch("second-provider-restore");
        let transport = Canned::new();
        transport.answer_forecast(HERE);
        let gale_end = Time::from_unix(START + 7200);
        transport.answer(WARNINGS_URL, HERE, &format!("gale severe {gale_end}"));
        let mut refresh = with_warnings(&transport, &folder);
        let load = refresh.settings_changed(here(), at(0));
        run(&mut refresh, &transport, load, 0);
        assert_eq!(
            names_in(&folder),
            [
                "almanac-hourly.json",
                "almanac-outlook.json",
                "almanac-warnings.json"
            ]
        );

        for (files, kinds) in refresh.removals() {
            files.remove_kinds(kinds);
        }
        assert!(names_in(&folder).is_empty(), "{:?}", names_in(&folder));
    }

    // A 200 answer whose body does not read is a data error and is not
    // kept: with nothing kept the cache stays empty, and over a good answer
    // that is no longer fresh the good answer stays, for a failed round to
    // be shown from.
    #[test]
    fn the_test_provider_keeps_no_body_that_does_not_read() {
        let transport = Canned::new();
        let almanac = Almanac::with_warnings(transport.clone());
        let place = Place::new(39.74, -104.99);
        let mut cache = MemoryCache::new();
        transport.set_clock(Time::from_unix(START));
        transport.answer(HOURLY_URL, HERE, "not a reading");
        transport.answer(WARNINGS_URL, HERE, "gale");
        let now = Time::from_unix(START);
        let fetched = crate::provider::fetch(&almanac, &place, now, &mut cache);
        assert_eq!(fetched.unwrap_err(), unreadable("hourly"));
        let warned = crate::provider::fetch_alerts(&almanac, &place, now, &mut cache);
        assert_eq!(warned.unwrap_err(), unreadable("warnings"));
        assert_eq!(cache.get(HOURLY_URL), None);
        assert_eq!(cache.get(WARNINGS_URL), None);

        transport.answer_forecast(HERE);
        crate::provider::fetch(&almanac, &place, now, &mut cache).unwrap();
        let good = cache.get(HOURLY_URL).unwrap().clone();
        transport.answer(HOURLY_URL, HERE, "not a reading");
        let later = now.plus(HOURLY_LIFETIME);
        transport.set_clock(later);
        let fetched = crate::provider::fetch(&almanac, &place, later, &mut cache);
        assert_eq!(fetched.unwrap_err(), unreadable("hourly"));
        assert_eq!(cache.get(HOURLY_URL), Some(&good));
    }
}
