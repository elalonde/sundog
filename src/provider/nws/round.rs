//! One round of NWS requests for a place, in order, and the model made from
//! their answers.

use super::model::{Points, Round, make_model, stations, usable_observation};
use super::request::{Kind, ORIGIN, Requests};
use crate::cache::MemoryCache;
use crate::http::Transport;
use crate::provider::{Answer, Forecast, Place, ProviderError, Through, UnlessAbandoned};
use crate::time::Time;

/// Runs a round for `place` at `now`, one request at a time. The point and
/// the two forecasts are required: when one fails, the round stops there
/// with its error. The grid data, the station list and the observations
/// are optional: when one fails, the model is made without it.
pub fn round(
    transport: &dyn Transport,
    cache: &mut MemoryCache,
    place: &Place,
    now: Time,
) -> Result<Forecast, ProviderError> {
    run(
        Requests {
            transport: Some(transport),
            cache,
            now,
        },
        place,
    )
}

/// Makes the model of `place` at `now` from the kept answers alone, fresh
/// or not, as at start from the disk. An answer that is not kept counts as
/// failed, so the model needs at least the point and the two forecasts.
pub fn cached_round(
    cache: &mut MemoryCache,
    place: &Place,
    now: Time,
) -> Result<Forecast, ProviderError> {
    run(
        Requests {
            transport: None,
            cache,
            now,
        },
        place,
    )
}

fn run(mut requests: Requests<'_>, place: &Place) -> Result<Forecast, ProviderError> {
    let now = requests.now;
    let points_answer = requests.get(Kind::Points, &points_url(place))?;
    let points = Points::read(&points_answer.body)?;
    let forecast = requests.get(Kind::Forecast, &points.forecast)?;
    let hourly = requests.get(Kind::Hourly, &points.forecast_hourly)?;
    let griddata = optional(
        Kind::Griddata,
        requests.get(Kind::Griddata, &points.forecast_grid_data),
    );
    let station_list = optional(
        Kind::Stations,
        requests.get(Kind::Stations, &points.observation_stations),
    )
    .map(|answer| stations(&answer.body))
    .unwrap_or_default();

    // The stations are asked in the order of the list, nearest first, until
    // one has a usable observation; a station that fails is passed over.
    let mut observations = Vec::new();
    for station in station_list {
        let url = format!("{ORIGIN}/stations/{station}/observations/latest");
        let Some(answer) = optional(Kind::Observation, requests.get(Kind::Observation, &url))
        else {
            continue;
        };
        let usable = usable_observation(&answer.body, now);
        observations.push((station, answer));
        if usable {
            // Only the observation that gives the current conditions goes
            // to disk; with none usable, the file keeps the last one that
            // did.
            requests.cache.keep_on_disk(&url);
            break;
        }
    }

    make_model(
        now,
        &Round {
            points: &points_answer,
            forecast: &forecast,
            hourly: &hourly,
            griddata: griddata.as_ref(),
            observations: observations.iter().map(|(s, a)| (s.clone(), a)).collect(),
        },
    )
}

/// The answer of a request that the round can do without, or nothing when
/// it failed. The round goes on without it, so the failure would leave no
/// trace at all: it gets a log line here, such as `griddata failed:
/// service: HTTP 503`. A network failure has its line already, from the
/// request itself, and gets no second one.
fn optional(kind: Kind, result: Result<Answer, ProviderError>) -> Option<Answer> {
    match result {
        Ok(answer) => Some(answer),
        Err(ProviderError::Network) => None,
        Err(error) => {
            crate::log(&format!("{} failed: {}", kind.name(), error.log_text()));
            None
        }
    }
}

impl super::Nws {
    /// Asks whether `place` is inside the area that NWS covers, by the
    /// point request of the place: an answer that reads as a point is
    /// inside, a 404 whose body names a place outside the area is outside,
    /// and every other outcome, any other 404 among them, is the error,
    /// which says nothing of the area.
    ///
    /// `through` says which answers the check may use. Through the cache,
    /// it is the point request of the place's own round, so a fresh kept
    /// point answers it and a new answer is kept as any point is. Kept
    /// answers only, it makes no request, as at start from the disk. On its
    /// own, it asks the service and keeps nothing, so that the point of the
    /// current place in the cache and on disk stays that place's.
    pub fn area(
        &self,
        place: &Place,
        now: Time,
        through: Through<'_>,
    ) -> Result<bool, ProviderError> {
        let mut own = MemoryCache::new();
        let (abandoned, cache) = match through {
            Through::Cache(cache, abandoned) => (Some(abandoned), cache),
            Through::Kept(cache) => (None, cache),
            Through::Own(abandoned) => (Some(abandoned), &mut own),
        };
        let guarded = abandoned.map(|flag| UnlessAbandoned::new(self.transport.as_ref(), flag));
        let mut requests = Requests {
            transport: guarded.as_ref().map(|t| t as &dyn Transport),
            cache,
            now,
        };
        match requests.get(Kind::Points, &points_url(place)) {
            Ok(answer) => Points::read(&answer.body).map(|_| true),
            Err(ProviderError::NotCovered { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

/// The URL of the grid point of a place, with the place's 2-decimal text.
pub fn points_url(place: &Place) -> String {
    format!("{ORIGIN}/points/{}", place.text)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::http::{Response, Transport, TransportError};
    use crate::provider::Source;
    use crate::testing::{Scenario, TOO_LARGE, assert_matches_expected, recorded, to_json};
    use crate::time::parse_http_date;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Arc, Mutex};

    pub(crate) const POINTS: &str = "https://api.weather.gov/points/39.74,-104.99";
    pub(crate) const FORECAST: &str = "https://api.weather.gov/gridpoints/BOU/63,62/forecast";
    pub(crate) const HOURLY: &str = "https://api.weather.gov/gridpoints/BOU/63,62/forecast/hourly";
    pub(crate) const GRIDDATA: &str = "https://api.weather.gov/gridpoints/BOU/63,62";
    pub(crate) const STATIONS: &str = "https://api.weather.gov/gridpoints/BOU/63,62/stations";
    pub(crate) const KBJC: &str = "https://api.weather.gov/stations/KBJC/observations/latest";
    pub(crate) const KBKF: &str = "https://api.weather.gov/stations/KBKF/observations/latest";
    pub(crate) const KAPA: &str = "https://api.weather.gov/stations/KAPA/observations/latest";

    /// The Denver round, each URL with its recorded answer.
    pub(crate) const DENVER: [(&str, &str); 8] = [
        (POINTS, "nws/denver/points"),
        (FORECAST, "nws/denver/forecast"),
        (HOURLY, "nws/denver/hourly"),
        (GRIDDATA, "nws/denver/griddata"),
        (STATIONS, "nws/denver/stations"),
        (KBJC, "nws/denver/observation-kbjc"),
        (KBKF, "nws/denver/observation-kbkf"),
        (KAPA, "nws/denver/observation-kapa"),
    ];

    /// The alert request of Denver, which ends each round of the refresh.
    pub(crate) const ALERTS: &str = "https://api.weather.gov/alerts/active?point=39.74,-104.99";

    /// The alert request of Denver with its recorded answer, which has no
    /// alert.
    pub(crate) const DENVER_ALERTS: (&str, &str) = (ALERTS, "alerts/live/denver-none");

    /// The point request of Paris, a place outside the area of NWS.
    pub(crate) const PARIS_POINTS: &str = "https://api.weather.gov/points/48.85,2.35";

    /// The Denver round with some URLs answered by other files.
    pub(crate) fn denver_with(changes: &[(&'static str, &'static str)]) -> Scenario {
        let mut pairs: Vec<(&str, &str)> = DENVER
            .iter()
            .filter(|(url, _)| changes.iter().all(|(changed, _)| changed != url))
            .copied()
            .collect();
        pairs.extend_from_slice(changes);
        Scenario::new(&pairs)
    }

    /// Whether every value that only the grid gives is absent: the
    /// feels-like temperatures and the snow of the hours and the days.
    pub(crate) fn has_no_grid_values(model: &Forecast) -> bool {
        let hours = model
            .hourly
            .entries
            .iter()
            .all(|e| e.feels_like_c.is_none() && e.snow_mm.is_none());
        let days = model
            .daily
            .entries
            .iter()
            .all(|e| e.feels_like_high_c.is_none() && e.snow_mm.is_none());
        hours && days
    }

    /// Denver as configured, with more decimals than a request carries.
    pub(crate) fn denver() -> Place {
        Place::new(39.7392, -104.9903)
    }

    /// Now in the expected Denver model: the Date of the last observation
    /// that the round reads.
    pub(crate) fn denver_now() -> Time {
        parse_http_date(&recorded("nws/denver/observation-kapa").meta["date"]).unwrap()
    }

    /// A test transport, shared between the test and the provider, that
    /// serves the scenario the test set last, keeps every URL asked, and
    /// can hold one request until the test lets it go, as a slow server
    /// would.
    pub(crate) struct Desk {
        scenario: Mutex<Arc<Scenario>>,
        asked: Mutex<Vec<String>>,
        hold: Mutex<Option<Hold>>,
    }

    /// The start of the URL to hold, the sender that says the request has
    /// arrived, and the receiver that hears when it may go on.
    type Hold = (String, Sender<()>, Receiver<()>);

    impl Desk {
        pub(crate) fn new(scenario: Scenario) -> Arc<Desk> {
            Arc::new(Desk {
                scenario: Mutex::new(Arc::new(scenario)),
                asked: Mutex::new(Vec::new()),
                hold: Mutex::new(None),
            })
        }

        /// Serves `scenario` from now on, in place of the scenario before.
        pub(crate) fn serve(&self, scenario: Scenario) {
            *self.scenario.lock().unwrap() = Arc::new(scenario);
        }

        pub(crate) fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }

        /// Holds the next request whose URL starts with `prefix`. Gives the
        /// receiver that hears when it arrived and the sender that lets it
        /// go on.
        pub(crate) fn hold_next(&self, prefix: &str) -> (Receiver<()>, Sender<()>) {
            let (arrived, arrival) = channel();
            let (release, released) = channel();
            *self.hold.lock().unwrap() = Some((prefix.to_owned(), arrived, released));
            (arrival, release)
        }

        /// The transport for the provider to own, sharing this desk.
        pub(crate) fn transport(self: &Arc<Desk>) -> Box<dyn Transport> {
            Box::new(Front(self.clone()))
        }
    }

    struct Front(Arc<Desk>);

    impl Transport for Front {
        fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
            self.0.asked.lock().unwrap().push(url.to_owned());
            // The lock is let go before the request waits, so that the test
            // can go on using the desk meanwhile.
            let hold = {
                let mut hold = self.0.hold.lock().unwrap();
                hold.take_if(|(prefix, _, _)| url.starts_with(prefix.as_str()))
            };
            if let Some((_, arrived, release)) = hold {
                arrived.send(()).unwrap();
                release.recv().unwrap();
            }
            let scenario = self.0.scenario.lock().unwrap().clone();
            scenario.get(url, headers)
        }
    }

    /// A Denver round, in a cache bound to Denver as a job binds it before
    /// its first request: a cache bound to no place keeps nothing.
    fn run(scenario: &Scenario, cache: &mut MemoryCache) -> Result<Forecast, ProviderError> {
        cache.set_place(&denver().text);
        round(scenario, cache, &denver(), denver_now())
    }

    // A round with nothing kept asks the point with the place rounded to 2
    // decimals, then the two forecasts, the grid, the station list and the
    // stations in order until KAPA, the first usable one, and gives the
    // expected Denver model. A second round at the same time asks nothing,
    // since every answer is fresh; ten minutes later it asks only the
    // observations, whose lifetime is shortest.
    #[test]
    fn a_cold_round_asks_in_order_and_a_fresh_answer_is_not_asked_again() {
        use crate::testing::v02;
        let now = v02::answered_at("nws/denver/observation-kapa");
        let mut cache = MemoryCache::new();
        cache.set_place(&denver().text);
        let scenario = v02::scenario(&DENVER);
        let model = round(&scenario, &mut cache, &denver(), now).unwrap();
        assert_eq!(
            scenario.urls(),
            [
                POINTS, FORECAST, HOURLY, GRIDDATA, STATIONS, KBJC, KBKF, KAPA
            ]
        );
        let want = v02::expected("expected/denver/model.json");
        assert_matches_expected(&to_json(&model), &want);

        let again = v02::scenario(&DENVER);
        round(&again, &mut cache, &denver(), now).unwrap();
        assert_eq!(again.urls(), Vec::<String>::new());

        let later = v02::scenario(&DENVER);
        round(&later, &mut cache, &denver(), now.plus(600)).unwrap();
        assert_eq!(later.urls(), [KBJC, KBKF, KAPA]);
    }

    // Each request carries the User-Agent and Accept headers and no other,
    // and only the two forecasts add Feature-Flags.
    #[test]
    fn each_request_carries_exactly_its_headers() {
        let scenario = denver_with(&[]);
        run(&scenario, &mut MemoryCache::new()).unwrap();
        let user_agent = format!(
            "sundog/{} (https://github.com/elalonde/sundog)",
            env!("CARGO_PKG_VERSION")
        );
        let plain = vec![
            ("User-Agent".to_owned(), user_agent.clone()),
            ("Accept".to_owned(), "application/geo+json".to_owned()),
        ];
        let mut forecasts = plain.clone();
        forecasts.push((
            "Feature-Flags".to_owned(),
            "forecast_temperature_qv, forecast_wind_speed_qv".to_owned(),
        ));
        let asked = scenario.asked();
        assert_eq!(asked.len(), 8);
        for request in asked {
            let expected = if request.url == FORECAST || request.url == HOURLY {
                &forecasts
            } else {
                &plain
            };
            assert_eq!(&request.headers, expected, "{}", request.url);
        }
    }

    // A server error to the grid data gives the model without the feels-like
    // temperature and the snow, which only the grid holds; to the station
    // list, the current conditions from the hourly forecast; to a station,
    // the next station is asked. The same error to the point or to either
    // forecast fails the round, and nothing after it is asked.
    #[test]
    fn a_failed_optional_answer_is_left_out_and_a_failed_required_one_fails_the_round() {
        let error = "nws/hand/server-error-500";

        let scenario = denver_with(&[(GRIDDATA, error)]);
        let model = run(&scenario, &mut MemoryCache::new()).unwrap();
        assert!(has_no_grid_values(&model));
        assert_eq!(scenario.urls().len(), 8);

        let scenario = denver_with(&[(STATIONS, error)]);
        let model = run(&scenario, &mut MemoryCache::new()).unwrap();
        assert_eq!(model.current.unwrap().source, Source::Forecast);
        assert_eq!(
            scenario.urls(),
            [POINTS, FORECAST, HOURLY, GRIDDATA, STATIONS]
        );

        let scenario = denver_with(&[(KBJC, error)]);
        let model = run(&scenario, &mut MemoryCache::new()).unwrap();
        assert_eq!(model.current.unwrap().station.as_deref(), Some("KAPA"));

        for (required, asked) in [(POINTS, 1), (FORECAST, 2), (HOURLY, 3)] {
            let scenario = denver_with(&[(required, error)]);
            let result = run(&scenario, &mut MemoryCache::new());
            assert_eq!(
                result.unwrap_err(),
                ProviderError::Service {
                    status: 500,
                    wait_seconds: None
                },
                "{required}"
            );
            assert_eq!(scenario.urls().len(), asked, "{required}");
        }
    }

    // A redirect to a path on the server is followed, and its target's
    // answer is kept under the URL that was asked. A chain of three
    // redirects, absolute and relative, is followed; a fourth, or one to
    // another server, is a service error with the redirect's status, and
    // its target is never asked.
    #[test]
    fn redirects_are_followed_three_times_and_only_on_the_server() {
        let five_decimals = "https://api.weather.gov/points/39.7456,-104.9923";
        let three_decimals = "https://api.weather.gov/points/39.746,-104.992";
        let two_decimals = "https://api.weather.gov/points/39.75,-104.99";

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[
            (POINTS, "nws/errors/points-five-decimals"),
            (five_decimals, "nws/denver/points"),
        ]);
        run(&scenario, &mut cache).unwrap();
        assert_eq!(scenario.urls()[..3], [POINTS, five_decimals, FORECAST]);
        assert!(cache.get(POINTS).is_some());
        assert!(cache.get(five_decimals).is_none());

        let chain = [
            (POINTS, "nws/errors/points-five-decimals"),
            (five_decimals, "nws/derived/points-redirect-308"),
            (three_decimals, "nws/derived/points-redirect-307"),
        ];
        let mut pairs = chain.to_vec();
        pairs.push((two_decimals, "nws/denver/points"));
        let scenario = denver_with(&pairs);
        run(&scenario, &mut MemoryCache::new()).unwrap();
        assert_eq!(
            scenario.urls()[..5],
            [
                POINTS,
                five_decimals,
                three_decimals,
                two_decimals,
                FORECAST
            ]
        );

        let mut pairs = chain.to_vec();
        pairs.push((two_decimals, "nws/errors/points-five-decimals"));
        let scenario = denver_with(&pairs);
        let result = run(&scenario, &mut MemoryCache::new());
        assert_eq!(
            result.unwrap_err(),
            ProviderError::Service {
                status: 301,
                wait_seconds: None
            }
        );
        assert_eq!(
            scenario.urls(),
            [POINTS, five_decimals, three_decimals, two_decimals]
        );

        let scenario = denver_with(&[(POINTS, "nws/derived/points-redirect-other-origin")]);
        let result = run(&scenario, &mut MemoryCache::new());
        assert_eq!(
            result.unwrap_err(),
            ProviderError::Service {
                status: 301,
                wait_seconds: None
            }
        );
        assert_eq!(scenario.urls(), [POINTS]);
    }

    // A timeout to a forecast is a network error that fails the round; to
    // the grid data it leaves the grid out and the round succeeds.
    #[test]
    fn a_timeout_is_a_network_error() {
        let scenario = denver_with(&[(FORECAST, "nws/hand/timeout")]);
        let result = run(&scenario, &mut MemoryCache::new());
        assert_eq!(result.unwrap_err(), ProviderError::Network);

        let scenario = denver_with(&[(GRIDDATA, "nws/hand/timeout")]);
        assert!(run(&scenario, &mut MemoryCache::new()).is_ok());
    }

    // The grid answered 503 in a round that succeeds writes the one line of
    // that request, with the status and no text of the body. The grid whose
    // transport fails writes only the line of the request, with the
    // transport's words, and no second line for the same failure.
    #[test]
    fn a_failed_optional_request_writes_one_line_with_its_cause() {
        let scenario = denver_with(&[(GRIDDATA, "nws/hand/unavailable-503")]);
        crate::take_logged();
        assert!(run(&scenario, &mut MemoryCache::new()).is_ok());
        assert_eq!(crate::take_logged(), ["griddata failed: service: HTTP 503"]);

        let scenario = denver_with(&[(GRIDDATA, "nws/hand/timeout")]);
        assert!(run(&scenario, &mut MemoryCache::new()).is_ok());
        assert_eq!(
            crate::take_logged(),
            ["griddata failed: network: nws/hand/timeout: timeout"]
        );
    }

    // An unknown grid point answering the forecast fails the round and
    // drops the kept point, so the next round asks the point again first.
    // The same answer to the grid data drops the point too, but the round
    // succeeds without the grid.
    #[test]
    fn an_unknown_grid_point_drops_the_point_and_fails_only_a_forecast() {
        let unknown = "nws/errors/gridpoint-unknown";

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(FORECAST, unknown)]);
        let result = run(&scenario, &mut cache);
        assert_eq!(
            result.unwrap_err(),
            ProviderError::Service {
                status: 404,
                wait_seconds: None
            }
        );
        assert!(cache.get(POINTS).is_none());
        let next = denver_with(&[]);
        run(&next, &mut cache).unwrap();
        assert_eq!(next.urls()[..2], [POINTS, FORECAST]);

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(GRIDDATA, unknown)]);
        let model = run(&scenario, &mut cache).unwrap();
        assert!(has_no_grid_values(&model));
        assert!(cache.get(POINTS).is_none());
        let next = denver_with(&[]);
        run(&next, &mut cache).unwrap();
        assert_eq!(next.urls(), [POINTS, GRIDDATA]);
    }

    // A place outside the area of NWS is not covered, with the wait that
    // the answer's own lifetime gives, a day; it is not the wait of an
    // error.
    #[test]
    fn a_place_that_nws_does_not_cover_waits_a_day() {
        let paris = Place::new(48.85, 2.35);
        let scenario = Scenario::new(&[(PARIS_POINTS, "nws/errors/points-outside-us")]);
        let result = round(&scenario, &mut MemoryCache::new(), &paris, denver_now());
        assert_eq!(
            result.unwrap_err(),
            ProviderError::NotCovered {
                wait_seconds: 86400
            }
        );
        assert_eq!(scenario.urls().len(), 1);
    }

    // A forecast whose body was cut off is a data error, and that body is
    // not kept, so that it cannot stand for the forecast in a later round.
    #[test]
    fn a_truncated_body_is_a_data_error() {
        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(FORECAST, "nws/hand/forecast-truncated")]);
        let result = run(&scenario, &mut cache);
        assert_eq!(result.unwrap_err().kind(), "data");
        assert_eq!(scenario.urls(), [POINTS, FORECAST]);
        assert!(cache.get(FORECAST).is_none());
    }

    // A body cut short is a data error wherever it comes. At the grid data
    // the round still succeeds, without the values that only the grid
    // holds; at the station list the current conditions come from the
    // forecast; at the first station the next station is asked. None of
    // those bodies is kept. When a forecast kept from an earlier round is
    // no longer fresh and its new answer is cut short, the round fails and
    // the kept forecast stays as it was, for the panel to go on showing.
    #[test]
    fn a_body_that_does_not_read_is_never_kept() {
        let cut = "nws/hand/forecast-truncated";

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(GRIDDATA, cut)]);
        let model = run(&scenario, &mut cache).unwrap();
        assert!(has_no_grid_values(&model));
        assert_eq!(scenario.urls().len(), 8);
        assert!(cache.get(GRIDDATA).is_none());

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(STATIONS, cut)]);
        let model = run(&scenario, &mut cache).unwrap();
        assert_eq!(model.current.unwrap().source, Source::Forecast);
        assert_eq!(
            scenario.urls(),
            [POINTS, FORECAST, HOURLY, GRIDDATA, STATIONS]
        );
        assert!(cache.get(STATIONS).is_none());

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(KBJC, cut)]);
        let model = run(&scenario, &mut cache).unwrap();
        assert_eq!(scenario.urls()[5..], [KBJC, KBKF, KAPA]);
        assert_eq!(model.current.unwrap().station.as_deref(), Some("KAPA"));
        assert!(cache.get(KBJC).is_none());

        let mut cache = MemoryCache::new();
        run(&denver_with(&[]), &mut cache).unwrap();
        let kept = cache.get(FORECAST).unwrap().clone();
        let stale = kept.fresh_until.plus(1);
        let scenario = denver_with(&[(FORECAST, cut)]);
        let result = round(&scenario, &mut cache, &denver(), stale);
        assert_eq!(result.unwrap_err().kind(), "data");
        assert_eq!(scenario.urls().last().map(String::as_str), Some(FORECAST));
        assert_eq!(cache.get(FORECAST), Some(&kept));
    }

    // A body that the transport refuses as too large is a data error with
    // no wait, whatever its status would have been. At the 12-hour
    // forecast it ends the round there, and the point stays kept, since
    // nothing says that the grid of the place has moved. At the grid data
    // the round goes on and succeeds without the values that only the grid
    // holds. Neither refused body is kept.
    #[test]
    fn a_body_too_large_is_a_data_error_that_keeps_the_point() {
        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(FORECAST, TOO_LARGE)]);
        let error = run(&scenario, &mut cache).unwrap_err();
        assert!(matches!(error, ProviderError::Data(_)), "{error:?}");
        assert_eq!(scenario.urls(), [POINTS, FORECAST]);
        assert!(cache.get(POINTS).is_some());
        assert!(cache.get(FORECAST).is_none());

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(GRIDDATA, TOO_LARGE)]);
        let model = run(&scenario, &mut cache).unwrap();
        assert!(has_no_grid_values(&model));
        assert_eq!(scenario.urls().len(), DENVER.len());
        assert!(cache.get(GRIDDATA).is_none());
    }

    // Each answer that is valid JSON but lacks what the round needs is a
    // data error at its own URL of the Denver round, and is not kept. A
    // point whose forecast URL is on another server, or that has no hourly
    // URL, ends the round at the point, so the other server is never
    // asked; a 12-hour forecast with a period that does not say whether it
    // is day, or with an update time without its offset, ends it at the
    // forecast. An observation without its properties is passed over, and
    // with no other usable station the current conditions are those of the
    // current hour. A grid answer that is a list, not an object, leaves the
    // round to succeed without the values that only the grid holds.
    #[test]
    fn answers_that_do_not_read_as_their_kind_are_data_errors_and_not_kept() {
        for (url, file, asked) in [
            (POINTS, "nws/derived/points-url-other-origin", 1),
            (POINTS, "nws/derived/points-no-hourly", 1),
            (FORECAST, "nws/derived/forecast-no-daytime", 2),
            (FORECAST, "nws/derived/forecast-update-no-offset", 2),
        ] {
            let mut cache = MemoryCache::new();
            let scenario = denver_with(&[(url, file)]);
            let error = run(&scenario, &mut cache).unwrap_err();
            assert!(matches!(error, ProviderError::Data(_)), "{file}: {error:?}");
            let before: Vec<&str> = DENVER[..asked].iter().map(|(u, _)| *u).collect();
            assert_eq!(scenario.urls(), before, "{file}");
            assert!(cache.get(url).is_none(), "{file}");
        }

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(KAPA, "nws/derived/observation-no-properties")]);
        let model = run(&scenario, &mut cache).unwrap();
        let current = model.current.unwrap();
        assert_eq!(current.source, Source::Forecast);
        assert_eq!(current.station, None);
        let hour = model
            .hourly
            .entries
            .iter()
            .find(|e| e.start <= denver_now() && denver_now() < e.end)
            .unwrap();
        assert_eq!(current.time, hour.start);
        assert_eq!(scenario.urls().len(), DENVER.len());
        assert!(cache.get(KAPA).is_none());

        let mut cache = MemoryCache::new();
        let scenario = denver_with(&[(GRIDDATA, "nws/derived/griddata-list")]);
        let model = run(&scenario, &mut cache).unwrap();
        assert!(has_no_grid_values(&model));
        assert_eq!(scenario.urls().len(), DENVER.len());
        assert!(cache.get(GRIDDATA).is_none());
    }

    // The test transport serves a file at the URL of its pair, not at the
    // URL in its .meta, and refuses a body as too large where the pair says
    // so. A request for a URL outside the scenario fails at once: the round
    // stops at that request, with nothing asked after it.
    #[test]
    fn the_test_transport_serves_only_its_scenario() {
        let unknown = recorded("nws/errors/gridpoint-unknown");
        let scenario = Scenario::new(&[(FORECAST, "nws/errors/gridpoint-unknown")]);
        let headers = Kind::Forecast.headers();
        let answer = scenario.get(FORECAST, headers).unwrap();
        assert_eq!(answer.status, 404);
        assert_eq!(answer.body, unknown.body);
        let refusing = Scenario::new(&[(FORECAST, TOO_LARGE)]);
        assert_eq!(
            refusing.get(FORECAST, headers),
            Err(crate::http::TransportError::TooLarge)
        );
        let outside = catch_unwind(AssertUnwindSafe(|| {
            scenario.get(&unknown.meta["url"], headers)
        }));
        assert!(outside.is_err());

        let without_grid = Scenario::new(
            &DENVER
                .iter()
                .filter(|(url, _)| *url != GRIDDATA)
                .copied()
                .collect::<Vec<_>>(),
        );
        let result = catch_unwind(AssertUnwindSafe(|| {
            run(&without_grid, &mut MemoryCache::new())
        }));
        assert!(result.is_err());
        assert_eq!(without_grid.urls(), [POINTS, FORECAST, HOURLY, GRIDDATA]);
    }

    // Each answer of the expected error table, asked at its own URL with
    // the kind of its request, gives the expected error kind and wait; a
    // redirect is followed to its expected target, where the Denver point
    // answers, and a redirect to another server gives a service error
    // without asking its target. The table and the answers are those of the
    // revised test data, which add an observation with ice pellets.
    #[test]
    fn each_error_answer_gives_its_expected_kind_wait_and_target() {
        use crate::testing::v02;
        let rows = v02::read_tsv("expected/errors.tsv");
        assert!(rows.len() >= 14);
        assert!(
            rows.iter()
                .any(|row| row["file"] == "nws/derived/observation-ice-pellets.json")
        );
        for row in rows {
            let name = row["file"].strip_suffix(".json").unwrap();
            let meta = v02::recorded(name).meta;
            let kind = Kind::from_name(&meta["kind"]).unwrap();
            let url = meta["url"].as_str();
            let target = row["redirect_to"].as_str();
            let mut pairs = vec![(url, name)];
            if row["error"] == "redirect" {
                pairs.push((target, "nws/denver/points"));
            }
            let scenario = v02::scenario(&pairs);
            let mut cache = MemoryCache::new();
            let mut requests = Requests {
                transport: Some(&scenario),
                cache: &mut cache,
                now: denver_now(),
            };
            let result = requests.get(kind, url);

            let (error, wait, status) = match &result {
                Ok(_) if scenario.urls().len() > 1 => ("redirect", None, None),
                Ok(_) => ("none", None, None),
                Err(ProviderError::Service {
                    status,
                    wait_seconds,
                }) => ("service", *wait_seconds, Some(*status)),
                Err(ProviderError::NotCovered { wait_seconds }) => {
                    ("not_covered", Some(*wait_seconds), None)
                }
                Err(e) => (e.kind(), None, None),
            };
            assert_eq!(error, row["error"], "{name}");
            let wait = wait.map(|w| w.to_string()).unwrap_or_default();
            assert_eq!(wait, row["retry_after_s"], "{name}");
            if let Some(status) = status {
                assert_eq!(status.to_string(), row["status"], "{name}");
            }
            if !target.is_empty() {
                let location = super::super::request::location_target(&meta["location"]);
                assert_eq!(location, target, "{name}");
            }
            if row["error"] == "redirect" {
                assert_eq!(scenario.urls(), [url, target], "{name}");
            } else {
                assert_eq!(scenario.urls(), [url], "{name}");
            }
        }
    }
}
