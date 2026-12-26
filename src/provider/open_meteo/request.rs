//! The one request of an Open-Meteo round: its URL and headers, how long
//! its answer stays fresh, and what the status of its answer means.

use super::answer::{self, Body};
use crate::cache::{Event, MemoryCache, Moment, Use};
use crate::http::{Response, Transport, TransportError, USER_AGENT};
use crate::provider::{Answer, Place, ProviderError};
use crate::time::Time;

/// The one server that the provider sends requests to.
const ORIGIN: &str = "https://api.open-meteo.com";

/// The name of the one kind of answer, which the cache and its file use.
pub const KIND: &str = "forecast";

/// The values of the current conditions that the request asks for.
pub const CURRENT: [&str; 8] = [
    "temperature_2m",
    "apparent_temperature",
    "relative_humidity_2m",
    "wind_speed_10m",
    "wind_direction_10m",
    "wind_gusts_10m",
    "weather_code",
    "is_day",
];

/// The values of each hour: those of the current conditions, then the
/// chance of rain, the snow that falls in the hour, the dew point and the
/// amount of all precipitation as water.
///
/// The amount is `precipitation`, the sum of rain, showers and snowfall as
/// water, and not `rain` or `showers`: the other provider gives only an
/// amount of all precipitation, and both must measure the same thing.
pub const HOURLY: [&str; 12] = [
    "temperature_2m",
    "apparent_temperature",
    "relative_humidity_2m",
    "wind_speed_10m",
    "wind_direction_10m",
    "wind_gusts_10m",
    "weather_code",
    "is_day",
    "precipitation_probability",
    "snowfall",
    "dew_point_2m",
    "precipitation",
];

/// The values of each day, only those that a daily entry of the model
/// reads. The service counts a request as one call for each ten values it
/// asks, so a value that nothing shows would only spend the free quota;
/// the sun times stay the applet's own reckoning.
pub const DAILY: [&str; 7] = [
    "weather_code",
    "temperature_2m_max",
    "temperature_2m_min",
    "precipitation_probability_max",
    "snowfall_sum",
    "wind_speed_10m_max",
    "wind_gusts_10m_max",
];

/// How long an answer stays fresh, whatever its headers say. It is a
/// minute under the 15 minutes at which the service steps its current
/// conditions and at which the applet refreshes by default: a round starts
/// one interval after the start of the round that fetched, a moment before
/// that answer is one interval old, so a lifetime of a whole interval
/// would let every other round use the old answer.
pub const LIFETIME_SECONDS: i64 = 840;

/// The headers of the request, and no others: the service needs no key or
/// any other identity.
const HEADERS: [(&str, &str); 2] = [("User-Agent", USER_AGENT), ("Accept", "application/json")];

/// The most of the service's reason for a refused request that goes into
/// the log line, in characters, so that a long text cannot flood the log.
const REASON_LIMIT: usize = 200;

/// The URL of the forecast of a place, with the place's two texts of 2
/// decimals and every parameter in a fixed order. Times come back as local
/// texts of the place's own time zone with one offset for the whole
/// answer. The units are named although they are the service's defaults,
/// so that a change of those defaults changes no value the applet shows.
pub fn url(place: &Place) -> String {
    let (latitude, longitude) = place
        .text
        .split_once(',')
        .unwrap_or((place.text.as_str(), ""));
    format!(
        "{ORIGIN}/v1/forecast?latitude={latitude}&longitude={longitude}\
         &current={}&hourly={}&daily={}\
         &timezone=auto&forecast_days=7\
         &temperature_unit=celsius&wind_speed_unit=kmh&precipitation_unit=mm\
         &timeformat=iso8601",
        CURRENT.join(","),
        HOURLY.join(","),
        DAILY.join(",")
    )
}

/// The forecast answer of a place: the kept one while it is fresh, else a
/// new one when there is a transport. A new answer that reads is kept and
/// goes to disk; one that does not read, and every error, keep nothing, so
/// that the answer kept before stays for a failed round to show. With no
/// transport, as at start, the kept answer is used fresh or not.
pub fn get(
    transport: Option<&dyn Transport>,
    cache: &mut MemoryCache,
    place: &Place,
    now: Time,
) -> Result<(Answer, Body), ProviderError> {
    let url = url(place);
    let moment = match transport {
        Some(_) => Moment::Job(now),
        None => Moment::Start,
    };
    match (cache.use_of(&url, moment), transport) {
        (Use::Kept(answer), _) => {
            let body = answer::read(&answer.body).map_err(ProviderError::Data)?;
            Ok((answer, body))
        }
        (Use::Ask, Some(transport)) => {
            let asked = ask(transport, cache, &url);
            if asked.is_err() {
                cache.step(Event::AnswerNotKept);
            }
            asked
        }
        (Use::Ask | Use::Missing, _) => Err(ProviderError::Network),
    }
}

/// Asks the service for the answer of `url`, and keeps it when it reads.
fn ask(
    transport: &dyn Transport,
    cache: &mut MemoryCache,
    url: &str,
) -> Result<(Answer, Body), ProviderError> {
    // The network error passed on carries no text, so the transport's
    // words go to the log here, where the request is known.
    let response = transport.get(url, &HEADERS).map_err(|e| match e {
        TransportError::Network(words) => {
            crate::http::log_no_answer(KIND, &words, &[url]);
            ProviderError::Network
        }
        TransportError::NotSent => ProviderError::Network,
        TransportError::TooLarge => ProviderError::Data(format!("{KIND}: too large")),
    })?;
    if response.status != 200 {
        // A redirect is not followed either: the service sends none, so
        // one comes from something between the applet and the service.
        crate::log(&log_line(&response));
        return Err(ProviderError::Service {
            status: response.status,
            wait_seconds: response.retry_after(),
        });
    }
    let body = answer::read(&response.body).map_err(ProviderError::Data)?;
    let answer = cache.add(url, KIND, &response, LIFETIME_SECONDS);
    cache.keep_on_disk(url);
    Ok((answer, body))
}

/// The log line of an answer whose status is not a success. The service
/// refuses a request it cannot serve with 400 and its reason as a JSON
/// text, which says what was wrong; that reason goes into the line, cut
/// and on one line. No other body goes into the log: it may be a page of
/// some server between the applet and the service, with nothing in it that
/// helps.
fn log_line(response: &Response) -> String {
    let status = response.status;
    let reason = (status == 400)
        .then(|| serde_json::from_slice::<serde_json::Value>(&response.body).ok())
        .flatten()
        .and_then(|value| value.get("reason")?.as_str().map(str::to_owned));
    match reason {
        Some(reason) => {
            let reason: String = reason
                .chars()
                .take(REASON_LIMIT)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            format!("forecast answer: HTTP {status}: {reason}")
        }
        None => format!("forecast answer: HTTP {status}"),
    }
}
