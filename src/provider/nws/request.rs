//! One request to NWS: its headers, the redirects it follows, how long its
//! answer stays fresh, and what its status means.

use super::model::{check, outside_area};
use crate::cache::{Event, MemoryCache, Moment, Use};
use crate::http::{Response, Transport, TransportError, USER_AGENT};
use crate::provider::{Answer, ProviderError};
use crate::time::{Time, parse_http_date};

/// The one server that the provider sends requests to. A URL that an
/// answer names, or a redirect points to, is used only on this server.
pub const ORIGIN: &str = "https://api.weather.gov";

/// Whether a URL is on the NWS server, as a whole host: a URL such as
/// `https://api.weather.gov.example.com/` is not.
pub fn on_origin(url: &str) -> bool {
    url.strip_prefix(ORIGIN)
        .is_some_and(|rest| rest.starts_with('/'))
}

const ACCEPT: (&str, &str) = ("Accept", "application/geo+json");

/// Without this header the two forecasts give temperatures and wind
/// speeds as bare numbers and texts such as `10 mph`; with it they give
/// quantities with a unit code, as every other answer does.
const FEATURE_FLAGS: (&str, &str) = (
    "Feature-Flags",
    "forecast_temperature_qv, forecast_wind_speed_qv",
);

/// The statuses of a redirect that is followed.
const REDIRECTS: [u16; 4] = [301, 302, 307, 308];

/// How many redirects in a row a request follows. NWS sends one for a
/// place with too many decimals; a longer chain is a fault of the server,
/// and following it without end would hold the round.
const MAX_REDIRECTS: usize = 3;

/// What an answer holds, by the request that asked for it. The name of a
/// kind is the one that the cache and the expected files use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The grid point of the place, with the URLs of the other answers.
    Points,
    /// The forecast in 12-hour periods.
    Forecast,
    /// The forecast hour by hour.
    Hourly,
    /// The raw grid layers, for what the two forecasts lack.
    Griddata,
    /// The observation stations near the grid point.
    Stations,
    /// The latest observation of one station.
    Observation,
    /// The active alerts for the place.
    Alerts,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Points,
        Kind::Forecast,
        Kind::Hourly,
        Kind::Griddata,
        Kind::Stations,
        Kind::Observation,
        Kind::Alerts,
    ];

    /// The name of each kind of `ALL`, in the same order, built from
    /// `name` so that each name is written once.
    pub const NAMES: [&'static str; Kind::ALL.len()] = {
        let mut names = [""; Kind::ALL.len()];
        let mut i = 0;
        while i < names.len() {
            names[i] = Kind::ALL[i].name();
            i += 1;
        }
        names
    };

    pub const fn name(self) -> &'static str {
        match self {
            Kind::Points => "points",
            Kind::Forecast => "forecast",
            Kind::Hourly => "hourly",
            Kind::Griddata => "griddata",
            Kind::Stations => "stations",
            Kind::Observation => "observation",
            Kind::Alerts => "alerts",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// How long an answer of this kind stays fresh when its headers do not
    /// say: a grid point and its stations change rarely, a forecast is
    /// issued about every hour, and an observation every few minutes. An
    /// alert can be issued at any moment, so its answer is asked again
    /// after a minute, the shortest time the cache keeps any answer.
    fn default_lifetime(self) -> i64 {
        match self {
            Kind::Points | Kind::Stations => 86400,
            Kind::Forecast | Kind::Hourly | Kind::Griddata => 3600,
            Kind::Observation => 600,
            Kind::Alerts => 60,
        }
    }

    /// The headers of a request of this kind, and no others.
    pub fn headers(self) -> &'static [(&'static str, &'static str)] {
        const PLAIN: [(&str, &str); 2] = [("User-Agent", USER_AGENT), ACCEPT];
        const FORECASTS: [(&str, &str); 3] = [("User-Agent", USER_AGENT), ACCEPT, FEATURE_FLAGS];
        match self {
            Kind::Forecast | Kind::Hourly => &FORECASTS,
            _ => &PLAIN,
        }
    }
}

/// How long an answer stays fresh, in seconds, from its headers: no time at
/// all when `Cache-Control` forbids keeping it, else its `max-age`, else
/// the time from its `Date` to its `Expires`, else the default of its kind.
///
/// A `max-age` counts only when its value is ASCII digits. Any other value,
/// such as a word, nothing, or a negative or signed number, is read as if
/// the directive were absent, so the `Expires` of the answer still gives
/// its lifetime: reading such a value as 0 would ask the same URL again at
/// every round.
///
/// Whichever header gives it, a lifetime is at most one day, the longest
/// wait the applet keeps to after an error. A `max-age` of more digits than
/// any integer holds is that one day too, so that no answer is kept for good
/// and none is asked for again at once.
pub fn lifetime(kind: Kind, response: &Response) -> i64 {
    header_lifetime(kind, response).min(MAX_LIFETIME)
}

/// The longest time an answer stays fresh, in seconds: the longest wait
/// after an error, so that the two caps cannot drift apart.
const MAX_LIFETIME: i64 = crate::schedule::MAX_ERROR_WAIT_SECONDS as i64;

/// The lifetime of an answer as its headers give it, before the cap of one
/// day.
fn header_lifetime(kind: Kind, response: &Response) -> i64 {
    if let Some(control) = response.header("cache-control") {
        let directives: Vec<(String, Option<&str>)> = control
            .split(',')
            .map(|d| match d.split_once('=') {
                Some((name, value)) => (name.trim().to_ascii_lowercase(), Some(value.trim())),
                None => (d.trim().to_ascii_lowercase(), None),
            })
            .collect();
        if directives
            .iter()
            .any(|(name, _)| name == "no-store" || name == "no-cache")
        {
            return 0;
        }
        let max_age = directives.iter().find_map(|(name, value)| {
            let digits = value.filter(|_| name == "max-age")?.trim_matches('"');
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // A number too large to hold is a very long lifetime, not none,
            // and the caller cuts it to one day.
            Some(digits.parse::<i64>().unwrap_or(i64::MAX))
        });
        if let Some(seconds) = max_age {
            return seconds;
        }
    }
    let date = |name: &str| response.header(name).and_then(parse_http_date);
    if let (Some(expires), Some(date)) = (date("expires"), date("date")) {
        return expires.seconds_since(date).max(0);
    }
    kind.default_lifetime()
}

/// The error of an answer whose status the provider does not accept, with
/// the wait that its `Retry-After` header asks for.
fn service(response: &Response) -> ProviderError {
    ProviderError::Service {
        status: response.status,
        wait_seconds: response.retry_after(),
    }
}

/// The URL that a `Location` header names, with a path read against the
/// NWS server.
pub fn location_target(location: &str) -> String {
    if location.starts_with('/') && !location.starts_with("//") {
        format!("{ORIGIN}{location}")
    } else {
        location.to_owned()
    }
}

/// The requests of one round: what the cache gives a provider, and the
/// transport for what it does not.
pub struct Requests<'a> {
    /// Where new answers come from; with none, only kept answers are used,
    /// fresh or not, as at start before any request.
    pub transport: Option<&'a dyn Transport>,
    pub cache: &'a mut MemoryCache,
    /// The time the round runs at, which decides what is still fresh.
    pub now: Time,
}

impl Requests<'_> {
    /// The answer of `url`: the kept one while it is fresh, else a new one,
    /// which is kept when it reads as an answer of its kind. A body that
    /// does not read is not kept, so that it cannot replace a good answer
    /// that a failed round could still show. Every new answer but an
    /// observation goes to disk; the round decides which observation does.
    pub fn get(&mut self, kind: Kind, url: &str) -> Result<Answer, ProviderError> {
        let moment = match self.transport {
            Some(_) => Moment::Job(self.now),
            None => Moment::Start,
        };
        match (self.cache.use_of(url, moment), self.transport) {
            (Use::Kept(answer), _) => Ok(answer),
            (Use::Ask, Some(transport)) => {
                let asked = self.ask(transport, kind, url);
                if asked.is_err() {
                    self.cache.step(Event::AnswerNotKept);
                }
                asked
            }
            (Use::Ask | Use::Missing, _) => Err(ProviderError::Network),
        }
    }

    fn ask(
        &mut self,
        transport: &dyn Transport,
        kind: Kind,
        url: &str,
    ) -> Result<Answer, ProviderError> {
        let response = follow(transport, kind, url)?;
        match response.status {
            200 => {
                check(kind, &response.body)?;
                let lifetime = lifetime(kind, &response);
                let answer = self.cache.add(url, kind.name(), &response, lifetime);
                if kind != Kind::Observation {
                    self.cache.keep_on_disk(url);
                }
                Ok(answer)
            }
            // NWS answers 404 for a place outside the area it covers, names
            // that in the body, and says how long that answer holds. A 404
            // to the point request with any other body is a failure like
            // any other status, so that it changes no area.
            404 if kind == Kind::Points && outside_area(&response.body) => {
                Err(ProviderError::NotCovered {
                    wait_seconds: lifetime(kind, &response),
                })
            }
            // A grid point that NWS no longer knows means that the grid of
            // the place has moved, so the next round asks for the point
            // again instead of reusing the URLs of the old one.
            404 if matches!(kind, Kind::Forecast | Kind::Hourly | Kind::Griddata) => {
                self.cache.drop_kind(Kind::Points.name());
                Err(service(&response))
            }
            _ => Err(service(&response)),
        }
    }
}

/// Asks for `url`, following redirects on the NWS server, and gives the
/// first answer that is not a redirect. A request that gets no answer logs
/// the transport's words here, under the name of its kind, because the
/// network error passed on carries no text.
fn follow(transport: &dyn Transport, kind: Kind, first: &str) -> Result<Response, ProviderError> {
    let mut url = first.to_owned();
    let mut redirects = 0;
    loop {
        let response = transport.get(&url, kind.headers()).map_err(|e| match e {
            TransportError::Network(words) => {
                crate::http::log_no_answer(kind.name(), &words, &[first, &url]);
                ProviderError::Network
            }
            TransportError::NotSent => ProviderError::Network,
            TransportError::TooLarge => ProviderError::Data(format!("{}: too large", kind.name())),
        })?;
        if !REDIRECTS.contains(&response.status) {
            return Ok(response);
        }
        redirects += 1;
        let target = response.header("location").map(location_target);
        match target {
            Some(target) if redirects <= MAX_REDIRECTS && on_origin(&target) => url = target,
            _ => return Err(service(&response)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Scenario, recorded, v02};

    // The names that a restore of the defaults removes from the cache
    // folder are the names of every kind, the alert answer among them, in
    // the order of `ALL`, so that no file of a kind is left behind.
    #[test]
    fn the_names_of_the_kinds_are_those_of_every_kind_in_order() {
        let names: Vec<&str> = Kind::ALL.into_iter().map(Kind::name).collect();
        assert_eq!(names, Kind::NAMES);
        assert!(Kind::NAMES.contains(&"alerts"));
    }

    // Each recorded answer, read with the kind of its request, has the
    // lifetime of the expected freshness table: no-cache gives 0, max-age
    // wins over Expires, and s-maxage is not read. The table and the
    // answers are those of the revised test data, which add an observation
    // with ice pellets.
    #[test]
    fn each_recorded_answer_has_its_expected_lifetime() {
        let rows = v02::read_tsv("expected/freshness.tsv");
        assert!(rows.len() >= 28);
        assert!(
            rows.iter()
                .any(|row| row["file"] == "nws/derived/observation-ice-pellets.json")
        );
        for row in rows {
            let name = row["file"].strip_suffix(".json").unwrap();
            let kind = Kind::from_name(&row["kind"]).unwrap();
            let answer = v02::response(name).unwrap();
            assert_eq!(answer.status.to_string(), row["status"], "{name}");
            assert_eq!(
                lifetime(kind, &answer).to_string(),
                row["lifetime_s"],
                "{name}"
            );
        }
    }

    /// The error that the recorded answer `file` gives to a request of
    /// `kind`, asked at the URL the answer was recorded at, and the URLs
    /// that the request asked. An error answer is never kept.
    fn error_of(kind: Kind, file: &str) -> (ProviderError, Vec<String>) {
        let url = recorded(file).meta["url"].clone();
        let scenario = Scenario::new(&[(&url, file)]);
        let mut cache = MemoryCache::new();
        let mut requests = Requests {
            transport: Some(&scenario),
            cache: &mut cache,
            now: Time::from_unix(1_795_483_945),
        };
        let error = requests.get(kind, &url).unwrap_err();
        assert!(cache.get(&url).is_none(), "{file}");
        (error, scenario.urls())
    }

    // A redirect without a Location cannot be followed: it is a service
    // error with the redirect's status, and nothing is asked after it. A
    // 503 whose Retry-After is a date waits from the answer's own Date, 120
    // seconds; on an answer without a Date it gives no wait. Both answers
    // date from before the test was written, so a wait read against the
    // local clock would come out as 0 for each and fail the test.
    #[test]
    fn answers_that_cannot_be_used_give_their_error() {
        let redirect = "nws/derived/points-redirect-no-location";
        let (error, asked) = error_of(Kind::Points, redirect);
        assert_eq!(
            error,
            ProviderError::Service {
                status: 301,
                wait_seconds: None
            }
        );
        assert_eq!(asked, [recorded(redirect).meta["url"].as_str()]);

        for (file, wait) in [
            ("nws/derived/unavailable-503-date", Some(120)),
            ("nws/derived/unavailable-503-date-no-date", None),
        ] {
            let (error, asked) = error_of(Kind::Hourly, file);
            assert_eq!(
                error,
                ProviderError::Service {
                    status: 503,
                    wait_seconds: wait
                },
                "{file}"
            );
            assert_eq!(asked.len(), 1, "{file}");
        }
    }

    // Only a URL on the NWS server as a whole host counts as on it.
    #[test]
    fn only_urls_on_the_nws_server_are_on_its_origin() {
        assert!(on_origin("https://api.weather.gov/points/39.74,-104.99"));
        assert!(!on_origin("https://api.weather.gov"));
        assert!(!on_origin("https://api.weather.gov.example.com/points"));
        assert!(!on_origin("http://api.weather.gov/points"));
        assert!(!on_origin("https://example.com/points/39.74,-104.99"));
        assert_eq!(
            location_target("/points/39.75,-104.99"),
            "https://api.weather.gov/points/39.75,-104.99"
        );
        assert_eq!(
            location_target("//example.com/points"),
            "//example.com/points"
        );
    }
}
