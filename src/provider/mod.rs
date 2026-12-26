//! The provider layer: the forecast model and the alert model that the
//! rest of the applet reads, and the interface through which a weather
//! service fills them.
//!
//! Each weather service is a provider with its own folder under
//! `src/provider/`. This file is the only place outside those folders that
//! names a provider; the cache, the refresh and the view see only the
//! interface and the model, so that a second service can be added without
//! changing them.
//!
//! Every quantity of the model is held in one unit whatever the service
//! sent (°C, km/h, degrees, percent, mm), and a value the service did not
//! give is `None`, never 0. The view converts to the units the user picked.

pub mod alerts;
pub mod nws;
pub mod open_meteo;

pub use alerts::AlertList;

#[cfg(test)]
mod alert_source_tests;

use crate::cache::MemoryCache;
use crate::http::{RealTransport, Response, Transport, TransportError};
use crate::i18n::fl;
use crate::time::{Date, Time};
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The weather of one place, as one provider gave it at one moment.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Forecast {
    /// The moment the model was made for.
    pub now: Time,
    /// The IANA time zone of the place, such as `America/Denver`.
    pub time_zone: Option<String>,
    /// A short name of a town near the place, such as `Denver, CO`.
    pub nearby: Option<String>,
    pub current: Option<Current>,
    pub hourly: Series<HourlyEntry>,
    pub daily: Daily,
}

/// The daily entries in date order, with the times of the answer they came
/// from, and the periods of that answer that are still to come.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Daily {
    /// When the service made the forecast, if it said.
    pub issued_at: Option<Time>,
    /// When the applet received the answer.
    pub fetched_at: Time,
    /// Until when the cache counts that answer as fresh.
    pub fresh_until: Time,
    pub entries: Vec<DailyEntry>,
    /// Each half-day period of the forecast that ends after now, in the
    /// order of the answer. A daily entry joins a day to its night, so a
    /// night before the first day, such as tonight in the evening, is in
    /// no entry; it is here, for the line of the next period.
    pub periods: Vec<ForecastPeriod>,
}

/// One half-day period of the forecast as the service names and words it,
/// such as `Tonight` or `Tuesday`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastPeriod {
    pub name: Option<String>,
    /// How the provider made `name`, when it named the period itself
    /// rather than taking the name from the service, so that the view can
    /// show the name in the language in use; a service's own name is shown
    /// as it came. The model holds the English name only, so this is left
    /// out of its JSON form.
    #[serde(skip)]
    pub made_name: Option<PeriodName>,
    pub start: Time,
    pub end: Time,
    pub is_day: bool,
    pub condition: Condition,
    /// The provider's own words for the weather, when it has them; see
    /// `HourlyEntry::condition_text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition_text: Option<String>,
    /// The service's short words for the period, such as `Mostly Sunny`.
    pub short_text: Option<String>,
    pub temperature_c: Option<f64>,
    pub precip_chance_pct: Option<f64>,
}

/// How a provider that names its periods itself made a period's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodName {
    /// The day period of today.
    Today,
    /// The night that follows today's day period.
    Tonight,
    /// The night that holds the midnight at which today began.
    Overnight,
    /// The day period of a later date, named by its weekday.
    Day(Date),
    /// The night after the day period of a later date, named by that
    /// date's weekday.
    Night(Date),
}

impl PeriodName {
    /// The name in the language in use.
    pub fn words(self) -> String {
        match self {
            PeriodName::Today => fl!("panel-period-today"),
            PeriodName::Tonight => fl!("panel-period-tonight"),
            PeriodName::Overnight => fl!("panel-period-overnight"),
            PeriodName::Day(date) => date.weekday_words(),
            PeriodName::Night(date) => {
                fl!("panel-period-weekday-night", weekday = date.weekday_words())
            }
        }
    }
}

impl ForecastPeriod {
    /// The name of the period as the view shows it: the provider's own
    /// name in the language in use, or the service's name as it came.
    pub fn shown_name(&self) -> Option<String> {
        match self.made_name {
            Some(made) => Some(made.words()),
            None => self.name.clone(),
        }
    }
}

/// A provider's own words for a condition, `own` as the provider put them
/// in the model, in the language in use. A provider that makes its words
/// from a table of its own gives the message of each words of that table;
/// for other words this gives `None`, and they are shown as they came. The
/// English words are never looked up among all the messages, since a
/// service may send the same words as the English text of a message.
pub fn own_words(own: &str) -> Option<String> {
    open_meteo::wmo::words(own)
}

/// A list of forecast entries in time order, with the times of the answer
/// they came from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Series<E> {
    /// When the service made the forecast, if it said.
    pub issued_at: Option<Time>,
    /// When the applet received the answer.
    pub fetched_at: Time,
    /// Until when the cache counts that answer as fresh.
    pub fresh_until: Time,
    pub entries: Vec<E>,
}

/// Whether the current conditions were measured at a station or taken from
/// the forecast of the current hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Observation,
    Forecast,
}

/// The weather right now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Current {
    pub source: Source,
    /// The ID of the station that measured the values, for an observation.
    pub station: Option<String>,
    /// When the values were measured, or the start of the forecast hour.
    pub time: Time,
    pub fetched_at: Time,
    pub fresh_until: Time,
    pub is_day: bool,
    pub condition: Condition,
    /// The provider's own words for the weather, when it has them; see
    /// `HourlyEntry::condition_text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition_text: Option<String>,
    pub temperature_c: Option<f64>,
    pub feels_like_c: Option<f64>,
    pub wind_speed_kmh: Option<f64>,
    /// The direction the wind comes from, in degrees clockwise from north.
    pub wind_direction_deg: Option<f64>,
    pub wind_gust_kmh: Option<f64>,
    pub humidity_pct: Option<f64>,
    pub precip_chance_pct: Option<f64>,
    /// Snow depth that falls in the hour, in mm.
    pub snow_mm: Option<f64>,
}

/// The forecast of one hour.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HourlyEntry {
    pub start: Time,
    pub end: Time,
    pub is_day: bool,
    pub condition: Condition,
    /// The provider's own words for the weather, such as `Light rain`,
    /// which tell apart weathers that share one condition and one icon.
    /// Where the words of the condition are shown, these take their place
    /// when present. A provider whose codes are the conditions themselves
    /// leaves it absent. An absent one is left out of the JSON form, so
    /// that the expected files of such a provider, the models under
    /// `tests/data/expected/` that the tests compare with, need no key for
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition_text: Option<String>,
    pub temperature_c: Option<f64>,
    pub feels_like_c: Option<f64>,
    pub wind_speed_kmh: Option<f64>,
    pub wind_direction_deg: Option<f64>,
    pub wind_gust_kmh: Option<f64>,
    pub humidity_pct: Option<f64>,
    pub precip_chance_pct: Option<f64>,
    /// Snow depth that falls in the hour, in mm.
    pub snow_mm: Option<f64>,
    pub dew_point_c: Option<f64>,
    /// All precipitation of the hour as liquid water, in mm: rain, snow and
    /// ice together, melted. It is not in the same measure as `snow_mm`,
    /// which is the depth of the snow itself (10 mm of snow is about 1 mm
    /// of water). Rain alone is not kept, because one provider gives no
    /// amount of rain alone.
    pub precip_mm: Option<f64>,
    /// The provider's own words for the hour, such as
    /// `Slight Chance Light Snow`. The written forecast of an hour and the
    /// tooltip of its column in the hours card read them. The words that
    /// the hours card, the panel's tooltip and the days show for the
    /// condition stay those of `condition_text` or of the condition, so
    /// that a provider's words here never replace them.
    pub short_text: Option<String>,
}

/// The forecast of one day, from the start of its daytime to the end of
/// the night that follows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DailyEntry {
    /// The local date of the place.
    pub date: Date,
    pub start: Time,
    pub end: Time,
    pub condition: Condition,
    /// The provider's own words for the weather, when it has them; see
    /// `HourlyEntry::condition_text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition_text: Option<String>,
    pub temp_high_c: Option<f64>,
    pub temp_low_c: Option<f64>,
    pub feels_like_high_c: Option<f64>,
    pub feels_like_low_c: Option<f64>,
    pub wind_speed_kmh: Option<f64>,
    pub wind_direction_deg: Option<f64>,
    pub wind_gust_kmh: Option<f64>,
    pub humidity_pct: Option<f64>,
    pub precip_chance_pct: Option<f64>,
    pub snow_mm: Option<f64>,
    /// The provider's text forecast of the day, as it gives it.
    pub day_text: Option<String>,
    /// The text forecast of the night after the day.
    pub night_text: Option<String>,
    /// The name that the provider gives that night, such as `Tuesday
    /// Night`.
    pub night_name: Option<String>,
}

/// The kind of weather, which together with day or night picks the icon.
/// A provider maps its own codes to these 41; nothing else reaches the
/// view. The sky words follow the share of the sky that cloud covers:
/// mostly clear is up to about three eighths, partly cloudy three to five,
/// mostly cloudy five to seven, cloudy the whole sky.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Clear,
    MostlyClear,
    PartlyCloudy,
    MostlyCloudy,
    Cloudy,
    /// The sky conditions above with a wind of about 20 mph or more.
    WindyClear,
    WindyMostlyClear,
    WindyPartlyCloudy,
    WindyMostlyCloudy,
    WindyCloudy,
    Fog,
    Haze,
    Smoke,
    /// Dust or sand in the air.
    Dust,
    Showers,
    /// Showers here and there, with a mostly clear sky between them.
    ShowersMostlyClear,
    /// Fine drops of rain, falling from a low grey sky.
    Drizzle,
    Rain,
    /// Rain that freezes on the ground into a glaze of ice.
    FreezingRain,
    RainFreezingRain,
    Snow,
    /// Snow that comes and goes, with clear sky between the falls.
    SnowShowers,
    RainSnow,
    Blizzard,
    /// Ice pellets: frozen raindrops that bounce.
    Sleet,
    RainSleet,
    SnowSleet,
    SnowFreezingRain,
    /// Soft pellets of snow, also called snow pellets or small hail. Real
    /// hail, the hard ice of a thunderstorm, is `Hail` below.
    Graupel,
    /// Very small, flat grains of ice, the solid kind of drizzle.
    SnowGrains,
    Thunderstorm,
    /// Scattered thunderstorms, with a partly cloudy sky between them.
    ThunderstormPartlyCloudy,
    /// Isolated thunderstorms, with a mostly clear sky between them.
    ThunderstormMostlyClear,
    /// A thunderstorm that brings hail.
    Hail,
    Tornado,
    Hurricane,
    TropicalStorm,
    Hot,
    Cold,
    /// Severe weather of no named kind. No provider of the applet gives it:
    /// the NWS provider names each kind of storm, and the weather codes of
    /// Open-Meteo have no general class of severe weather. It stays, with
    /// its icon and its words, so that a provider that reports only such a
    /// general class has a condition to give, rather than `Unknown`.
    #[allow(dead_code)]
    Severe,
    Unknown,
}

// The list is for the tests, which go through every condition.
#[cfg(test)]
impl Condition {
    pub const ALL: [Condition; 41] = [
        Condition::Clear,
        Condition::MostlyClear,
        Condition::PartlyCloudy,
        Condition::MostlyCloudy,
        Condition::Cloudy,
        Condition::WindyClear,
        Condition::WindyMostlyClear,
        Condition::WindyPartlyCloudy,
        Condition::WindyMostlyCloudy,
        Condition::WindyCloudy,
        Condition::Fog,
        Condition::Haze,
        Condition::Smoke,
        Condition::Dust,
        Condition::Showers,
        Condition::ShowersMostlyClear,
        Condition::Drizzle,
        Condition::Rain,
        Condition::FreezingRain,
        Condition::RainFreezingRain,
        Condition::Snow,
        Condition::SnowShowers,
        Condition::RainSnow,
        Condition::Blizzard,
        Condition::Sleet,
        Condition::RainSleet,
        Condition::SnowSleet,
        Condition::SnowFreezingRain,
        Condition::Graupel,
        Condition::SnowGrains,
        Condition::Thunderstorm,
        Condition::ThunderstormPartlyCloudy,
        Condition::ThunderstormMostlyClear,
        Condition::Hail,
        Condition::Tornado,
        Condition::Hurricane,
        Condition::TropicalStorm,
        Condition::Hot,
        Condition::Cold,
        Condition::Severe,
        Condition::Unknown,
    ];
}

impl Condition {
    /// The words for the condition in the tooltip. Each condition has its
    /// own words, so that the words alone tell every icon from the others:
    /// graupel, sleet and each mix with ice are named apart, and a windy
    /// sky names both its sky and the wind. The words are those of the
    /// language in use.
    pub fn text(self) -> String {
        match self {
            Condition::Clear => fl!("cond-clear"),
            Condition::MostlyClear => fl!("cond-mostly-clear"),
            Condition::PartlyCloudy => fl!("cond-partly-cloudy"),
            Condition::MostlyCloudy => fl!("cond-mostly-cloudy"),
            Condition::Cloudy => fl!("cond-cloudy"),
            Condition::WindyClear => fl!("cond-clear-and-windy"),
            Condition::WindyMostlyClear => fl!("cond-mostly-clear-and-windy"),
            Condition::WindyPartlyCloudy => fl!("cond-partly-cloudy-and-windy"),
            Condition::WindyMostlyCloudy => fl!("cond-mostly-cloudy-and-windy"),
            Condition::WindyCloudy => fl!("cond-cloudy-and-windy"),
            Condition::Fog => fl!("cond-fog"),
            Condition::Haze => fl!("cond-haze"),
            Condition::Smoke => fl!("cond-smoke"),
            Condition::Dust => fl!("cond-dust"),
            Condition::Showers => fl!("cond-showers"),
            Condition::ShowersMostlyClear => fl!("cond-showers-mostly-clear"),
            Condition::Hot => fl!("cond-hot"),
            Condition::Cold => fl!("cond-cold"),
            Condition::Drizzle => fl!("cond-drizzle"),
            Condition::Rain => fl!("cond-rain"),
            Condition::FreezingRain => fl!("cond-freezing-rain"),
            Condition::RainFreezingRain => fl!("cond-rain-and-freezing-rain"),
            Condition::Snow => fl!("cond-snow"),
            Condition::SnowShowers => fl!("cond-snow-showers"),
            Condition::RainSnow => fl!("cond-rain-and-snow"),
            Condition::Blizzard => fl!("cond-blizzard"),
            Condition::Sleet => fl!("cond-sleet"),
            Condition::RainSleet => fl!("cond-rain-and-sleet"),
            Condition::SnowSleet => fl!("cond-snow-and-sleet"),
            Condition::SnowFreezingRain => fl!("cond-snow-and-freezing-rain"),
            Condition::Graupel => fl!("cond-graupel"),
            Condition::SnowGrains => fl!("cond-snow-grains"),
            Condition::Thunderstorm => fl!("cond-thunderstorm"),
            Condition::ThunderstormPartlyCloudy => fl!("cond-thunderstorm-partly-cloudy"),
            Condition::ThunderstormMostlyClear => fl!("cond-thunderstorm-mostly-clear"),
            Condition::Hail => fl!("cond-thunderstorm-with-hail"),
            Condition::Tornado => fl!("cond-tornado"),
            Condition::Hurricane => fl!("cond-hurricane"),
            Condition::TropicalStorm => fl!("cond-tropical-storm"),
            Condition::Severe => fl!("cond-severe-weather"),
            Condition::Unknown => fl!("cond-unknown"),
        }
    }

    /// The name of the condition as the expected files write it, which is
    /// also how its icon files are named.
    pub fn name(self) -> &'static str {
        match self {
            Condition::Clear => "clear",
            Condition::MostlyClear => "mostly_clear",
            Condition::PartlyCloudy => "partly_cloudy",
            Condition::MostlyCloudy => "mostly_cloudy",
            Condition::Cloudy => "cloudy",
            Condition::WindyClear => "windy_clear",
            Condition::WindyMostlyClear => "windy_mostly_clear",
            Condition::WindyPartlyCloudy => "windy_partly_cloudy",
            Condition::WindyMostlyCloudy => "windy_mostly_cloudy",
            Condition::WindyCloudy => "windy_cloudy",
            Condition::Fog => "fog",
            Condition::Haze => "haze",
            Condition::Smoke => "smoke",
            Condition::Dust => "dust",
            Condition::Showers => "showers",
            Condition::ShowersMostlyClear => "showers_mostly_clear",
            Condition::Drizzle => "drizzle",
            Condition::Rain => "rain",
            Condition::FreezingRain => "freezing_rain",
            Condition::RainFreezingRain => "rain_freezing_rain",
            Condition::Snow => "snow",
            Condition::SnowShowers => "snow_showers",
            Condition::RainSnow => "rain_snow",
            Condition::Blizzard => "blizzard",
            Condition::Sleet => "sleet",
            Condition::RainSleet => "rain_sleet",
            Condition::SnowSleet => "snow_sleet",
            Condition::SnowFreezingRain => "snow_freezing_rain",
            Condition::Graupel => "graupel",
            Condition::SnowGrains => "snow_grains",
            Condition::Thunderstorm => "thunderstorm",
            Condition::ThunderstormPartlyCloudy => "thunderstorm_partly_cloudy",
            Condition::ThunderstormMostlyClear => "thunderstorm_mostly_clear",
            Condition::Hail => "hail",
            Condition::Tornado => "tornado",
            Condition::Hurricane => "hurricane",
            Condition::TropicalStorm => "tropical_storm",
            Condition::Hot => "hot",
            Condition::Cold => "cold",
            Condition::Severe => "severe",
            Condition::Unknown => "unknown",
        }
    }

    /// The condition of a name of the expected files.
    #[cfg(test)]
    pub fn from_name(name: &str) -> Option<Condition> {
        Condition::ALL.into_iter().find(|c| c.name() == name)
    }
}

impl Forecast {
    /// The answer that the panel's data comes from: the current conditions
    /// when there are any, else the hourly forecast. Both the age and the
    /// freshness come from this one answer, so that they never disagree.
    fn panel_times(&self) -> (Time, Time) {
        match &self.current {
            Some(current) => (current.fetched_at, current.fresh_until),
            None => (self.hourly.fetched_at, self.hourly.fresh_until),
        }
    }

    /// The age of the panel's data at `now`, in seconds. A clock that moved
    /// back gives an age of 0 rather than a negative one.
    pub fn age_seconds(&self, now: Time) -> i64 {
        now.seconds_since(self.panel_times().0).max(0)
    }

    /// When the answer that the panel's data comes from was received, the
    /// last time the service was reached for this forecast.
    pub fn fetched_at(&self) -> Time {
        self.panel_times().0
    }

    /// Until when the panel's data is fresh.
    pub fn fresh_until(&self) -> Time {
        self.panel_times().1
    }
}

/// Why a provider gave no forecast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderError {
    /// No answer arrived: no connection, no name resolution, a TLS failure
    /// or a timeout.
    Network,
    /// An answer arrived with a status that is not a success, or with a
    /// redirect that cannot be followed. `wait_seconds` is the service's
    /// own request to wait, when it sent one.
    Service {
        status: u16,
        wait_seconds: Option<i64>,
    },
    /// The provider has no forecast for this place; ask again only after
    /// the wait.
    NotCovered { wait_seconds: i64 },
    /// An answer arrived but could not be read. The detail says why, for the
    /// log line of the failure (`log_text`); the view shows one fixed message
    /// for every data error.
    Data(String),
}

impl ProviderError {
    /// The name of the kind of error, as the expected files write it.
    pub fn kind(&self) -> &'static str {
        match self {
            ProviderError::Network => "network",
            ProviderError::Service { .. } => "service",
            ProviderError::NotCovered { .. } => "not_covered",
            ProviderError::Data(_) => "data",
        }
    }

    /// The error as the log line of a failure gives it: the kind, then its
    /// cause, such as `service: HTTP 503` or `data: daily.time is not one
    /// day apart`. A network error is its kind alone, since it carries no
    /// text: the request that failed has already written the transport's
    /// words on a line of its own. The reason of a data error is cut to one
    /// short line with no URL in it, as every text from outside is.
    pub fn log_text(&self) -> String {
        match self {
            ProviderError::Network => self.kind().to_owned(),
            ProviderError::Service { status, .. } => format!("{}: HTTP {status}", self.kind()),
            // Only a 404 gives this kind, so the error holds no status.
            ProviderError::NotCovered { .. } => format!("{}: HTTP 404", self.kind()),
            ProviderError::Data(reason) => {
                format!("{}: {}", self.kind(), crate::http::log_detail(reason, &[]))
            }
        }
    }

    /// The wait that the error asks for before the place is asked again,
    /// in seconds, when it asks for one.
    pub fn wait_seconds(&self) -> Option<i64> {
        match self {
            ProviderError::Service { wait_seconds, .. } => *wait_seconds,
            ProviderError::NotCovered { wait_seconds } => Some(*wait_seconds),
            ProviderError::Network | ProviderError::Data(_) => None,
        }
    }
}

/// A place as providers receive it: the configured coordinates rounded to 2
/// decimals, once, here. Rounding before any request keeps the precise
/// location of the user from reaching any service, and gives the cache one
/// stable name for the place.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Latitude and longitude, comma-joined, such as `39.74,-104.99`.
    pub text: String,
    /// The latitude that the text reads as.
    pub latitude: f64,
    /// The longitude that the text reads as.
    pub longitude: f64,
}

impl Place {
    pub fn new(latitude: f64, longitude: f64) -> Place {
        let latitude = two_decimals(latitude);
        let longitude = two_decimals(longitude);
        Place {
            text: format!("{latitude},{longitude}"),
            latitude: latitude.parse().unwrap_or(0.0),
            longitude: longitude.parse().unwrap_or(0.0),
        }
    }
}

/// Whether a latitude and a longitude are finite and on the globe, the
/// ends included. The settings, the list of places and the place search
/// all ask this one function, so that a place one of them keeps is never
/// one that another refuses to make current.
pub fn on_globe(latitude: f64, longitude: f64) -> bool {
    latitude.is_finite()
        && latitude.abs() <= 90.0
        && longitude.is_finite()
        && longitude.abs() <= 180.0
}

/// The nearest 2-decimal text of the exact value, as C's `%.2f` writes it,
/// with a trailing zero kept and no sign on zero: a value just below zero
/// rounds to `0.00`, not `-0.00`. The texts of amounts round with
/// `units::decimals` instead, half away from zero, so the two give
/// different texts for a value such as 0.125 and cannot replace each other.
fn two_decimals(value: f64) -> String {
    let text = format!("{value:.2}");
    if text == "-0.00" {
        "0.00".to_owned()
    } else {
        text
    }
}

/// One answer as the provider reads it: the body as received, and the two
/// times the cache gives it.
#[derive(Clone, Debug)]
pub struct Answer {
    pub body: Vec<u8>,
    pub fetched_at: Time,
    pub fresh_until: Time,
}

/// What every provider gives the rest of the applet. A provider is shared
/// with the background task that runs a round, so it is safe to send to
/// another thread.
pub trait Provider: Send + Sync {
    /// A short fixed text that names the provider in the cache file.
    fn identity(&self) -> &'static str;

    /// Every kind of answer that the provider keeps in the cache folder,
    /// its alert answer among them: each names a file of the folder, which
    /// a restore of the defaults removes.
    fn kinds(&self) -> &'static [&'static str];

    /// How the service names itself on the About page, with its address
    /// and the credit line that its data asks for, so that the page names
    /// none.
    fn source(&self) -> crate::about::Source;

    /// Makes the model of a place at `now`, using the answers of the cache
    /// that are still fresh, asking for the others, and keeping the new
    /// answers in the cache. Once `abandoned` is set, no further request is
    /// sent; see `UnlessAbandoned`.
    fn fetch(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
    ) -> Result<Forecast, ProviderError>;

    /// Whether a body read back from the disk still reads as an answer of
    /// its kind, so that a damaged file is never used.
    fn reads_as(&self, kind: &str, body: &[u8]) -> bool;

    /// Makes the model of a place at `now` from the answers in the cache
    /// alone, fresh or not, with no request. Gives nothing when they are
    /// not enough for a model.
    fn cached_model(&self, place: &Place, now: Time, cache: &mut MemoryCache) -> Option<Forecast>;

    /// The provider's alerts, when it gives any. A provider that gives
    /// none is never asked for alerts, and no alert file is kept for it.
    fn alerts(&self) -> Option<&dyn AlertProvider> {
        None
    }
}

/// What a provider that gives alerts adds to the interface. Its alert
/// answer goes through the same cache as its forecast answers.
pub trait AlertProvider: Send + Sync {
    /// The kind of the alert answer in the cache and its file name, a text
    /// of the provider's own like the kinds of its forecast answers. The
    /// start reads that one file of a provider that gives a place its
    /// alerts but not its forecast.
    fn alert_kind(&self) -> &'static str;

    /// Gives the alerts of a place at `now`: the kept alert answer while it
    /// is fresh, else a new one, which is kept when it reads. Once
    /// `abandoned` is set, the request is not sent.
    fn fetch_alerts(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
    ) -> Result<AlertList, ProviderError>;

    /// Makes the alert list of a place from the kept alert answer alone,
    /// fresh or not, with no request. Gives nothing when there is no kept
    /// answer, or when its body does not read as an alert answer.
    fn cached_alerts(&self, place: &Place, cache: &MemoryCache) -> Option<AlertList>;
}

/// The transport of one background job, which sends nothing once the job
/// is abandoned. The refresh sets the flag when the place changes, or the
/// alert provider of a running alert request, and then drops whatever the
/// job gives. Without this, a dropped round kept sending the rest of its
/// requests, up to the observations of five stations; a user who stepped
/// through several places left such a round behind for each, and a "too
/// many requests" answer to them could fail the round of the place shown.
///
/// The flag is read before each request, a redirect among them, so that
/// the job stops at its next request. The request already on its way ends
/// as it would, and its answer is dropped with the rest of the job.
pub struct UnlessAbandoned<'a> {
    transport: &'a dyn Transport,
    abandoned: &'a AtomicBool,
}

impl<'a> UnlessAbandoned<'a> {
    pub fn new(transport: &'a dyn Transport, abandoned: &'a AtomicBool) -> UnlessAbandoned<'a> {
        UnlessAbandoned {
            transport,
            abandoned,
        }
    }
}

impl Transport for UnlessAbandoned<'_> {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        if self.abandoned.load(Ordering::SeqCst) {
            // The provider gives up this request as it gives up any that
            // got no answer, and logs nothing for one that was never sent.
            return Err(TransportError::NotSent);
        }
        self.transport.get(url, headers)
    }
}

/// The identity texts of the providers that a place can have as its
/// source, in the order the settings page lists them. The settings name a
/// source only by these texts, so that they name no service themselves.
pub const SOURCES: [&str; 2] = [INSIDE, OUTSIDE];

/// The identity of the provider whose point request decides the area, and
/// which a place gets while it is inside that area.
const INSIDE: &str = "nws";

/// The identity of the provider that a place gets outside that area.
const OUTSIDE: &str = "open-meteo";

/// Whether `text` names a provider of this version, so that a source
/// written by hand or by a later version is known as unknown.
pub fn is_source(text: &str) -> bool {
    SOURCES.contains(&text)
}

/// Whether a place with this area may have `source`: the provider that
/// decides the area cannot be the source of a place outside it, since it
/// has no forecast there.
pub fn allowed(source: &str, area: Area) -> bool {
    !(source == INSIDE && area == Area::Outside)
}

/// Whether a place is inside the area of the provider that has alerts and
/// a forecast only for its own country, as its point request last said.
/// The place keeps it, so that it is asked only until it is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Area {
    /// Not asked yet, or every ask failed.
    #[default]
    Unknown,
    Inside,
    Outside,
}

/// The identity of the provider of a place, from its source and its area.
/// A place with a source has that provider; a place at the default has
/// the provider of its area, and none while its area is not known, so
/// that nothing falls back to a provider the place may not need.
pub fn provider_of(source: Option<&str>, area: Area) -> Option<&'static str> {
    match source {
        Some(source) => chosen(Some(source)),
        None => match area {
            Area::Inside => Some(INSIDE),
            Area::Outside => Some(OUTSIDE),
            Area::Unknown => None,
        },
    }
}

/// The identity of the provider whose alerts a place gets: none with no
/// forecast provider; its forecast provider when that one has alerts;
/// else the provider of the area when the place is inside it and the user
/// lets that provider's alerts come with another forecast; else none, and
/// the place has no alerts at all. An area that is not known is never
/// inside, so no alerts are asked for a place that may be abroad.
pub fn alert_provider_of(
    forecast: Option<&str>,
    area: Area,
    with_other_sources: bool,
) -> Option<&'static str> {
    let forecast = chosen(forecast)?;
    let own = forecast == INSIDE;
    let lent = area == Area::Inside && with_other_sources;
    (own || lent).then_some(INSIDE)
}

/// Where the alerts of the current place come from, as the popup shows
/// it. With no place, or with no forecast provider yet, both fields are
/// none: there is no source whose alerts could be named or missed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlertSource {
    /// The identity of the provider whose alerts the place gets.
    pub provider: Option<&'static str>,
    /// For a place whose forecast provider has no alerts and that gets
    /// none from another provider, the two sentences that say so and where
    /// to turn instead.
    pub unsupported: Option<String>,
    /// For the same place, the last line of the panel's tooltip, which
    /// takes the place of the line of the active alerts: the first of the
    /// two sentences alone, the same whichever way the switch stands.
    pub tooltip_line: Option<String>,
}

/// The line that says that the forecast provider `forecast` gives no
/// alerts, with no full stop, since the panel's tooltip ends with it.
pub fn unsupported_line(forecast: &str) -> String {
    fl!("alert-unsupported-line", name = full_name(forecast))
}

/// The statement of a place that gets no alerts: the forecast provider
/// `forecast` has none, and then either the switch that would lend a US
/// place the alerts of the US service, when that is what is off, or a
/// pointer to the national weather service, since nothing in the applet
/// can give alerts there.
pub fn unsupported_statement(forecast: &str, area: Area, with_other_sources: bool) -> String {
    let next = if area == Area::Inside && !with_other_sources {
        fl!("alert-unsupported-switch-off")
    } else {
        fl!("alert-unsupported-follow")
    };
    // Each sentence is a message of its own, joined with one space, so
    // that no language has to translate half of a sentence.
    let first = fl!("alert-unsupported", name = full_name(forecast));
    format!("{first} {next}")
}

/// The choices of a place's source, in the order the settings list them:
/// the default first, then each provider.
pub const SOURCE_CHOICES: [Option<&str>; 3] = [None, Some(INSIDE), Some(OUTSIDE)];

/// The name of the default source, which lets the area choose, in English,
/// as the copied details of the About page and the choices of a source
/// list hold it.
pub const DEFAULT_SOURCE: &str = "Default";

/// The name of the default source in the language in use, as the settings
/// page draws it.
pub fn default_source() -> String {
    fl!("settings-source-default")
}

/// The full name of a provider, for wherever there is room for it: the
/// open list of sources, the item for new places and the notes.
pub fn full_name(identity: &str) -> &'static str {
    match identity {
        INSIDE => "US National Weather Service",
        _ => "Open-Meteo",
    }
}

/// The short name of a provider, for the closed list in a row of the
/// places, where the room is narrow.
pub fn short_name(identity: &str) -> &'static str {
    match identity {
        INSIDE => "US NWS",
        _ => "Open-Meteo",
    }
}

/// What the line under the tiles of the current conditions takes from one
/// provider. It lives here, so that the popup names no service; the words
/// of the line itself are messages of the popup.
#[derive(Clone, Copy, Debug)]
pub struct SourceWords {
    /// The credit that the provider's licence asks for next to its data;
    /// it follows the time after a middle dot.
    pub credit: Option<Credit>,
}

/// A credit that a provider's licence asks for, shown as a link. It has no
/// equality, since two function pointers to the same function may differ.
#[derive(Clone, Copy, Debug)]
pub struct Credit {
    /// Gives the text of the link in the language in use. It is a function
    /// and not the text, so that the text is written in the language
    /// chosen when the line is made.
    pub words: fn() -> String,
    /// The address that the link opens, the same in every language.
    pub address: &'static str,
}

/// The credit line of the provider for places outside the US area.
fn outside_credit() -> String {
    fl!("popup-source-credit")
}

/// What the source line takes from the provider with `identity`. A
/// forecast whose provider is not known, as while the default waits for
/// its area, comes from the provider asked first, which asks for no
/// credit, so its line has none.
pub fn source_words(identity: Option<&str>) -> SourceWords {
    match identity {
        Some(OUTSIDE) => SourceWords {
            credit: Some(Credit {
                words: outside_credit,
                address: "https://open-meteo.com/",
            }),
        },
        _ => SourceWords { credit: None },
    }
}

/// The name of a choice of source: the default, or a provider's full name.
pub fn choice_name(choice: Option<&str>) -> &'static str {
    choice.map_or(DEFAULT_SOURCE, full_name)
}

/// The short name of a choice of source: the default, or a provider's
/// short name.
pub fn choice_short_name(choice: Option<&str>) -> &'static str {
    choice.map_or(DEFAULT_SOURCE, short_name)
}

/// The name of a choice of source as the settings page draws it: the
/// default in the language in use, or a provider's full name, which stays
/// as it is in every language.
pub fn choice_name_shown(choice: Option<&str>) -> String {
    choice.map_or_else(default_source, |c| full_name(c).to_owned())
}

/// The choice that a written source stands for: the provider it names, or
/// the default for none and for a text that names no provider of this
/// version, as the settings page lists such a place.
pub fn chosen(source: Option<&str>) -> Option<&'static str> {
    SOURCES.iter().copied().find(|s| Some(*s) == source)
}

/// The note under a choice of source in the open list of a place with
/// this area: what the choice gives that place. The default says which
/// provider the area gives, and a provider says what it serves there.
pub fn choice_note(choice: Option<&str>, area: Area) -> String {
    match (choice, area) {
        (None, Area::Inside) => fl!("settings-source-note-default-inside"),
        (None, Area::Outside) => fl!("settings-source-note-default-outside"),
        (None, Area::Unknown) => fl!("settings-source-note-default-unknown"),
        (Some(INSIDE), Area::Outside) => fl!("settings-source-note-nws-outside"),
        (Some(INSIDE), _) => fl!("settings-source-note-nws"),
        (Some(_), Area::Inside) => fl!("settings-source-note-om-inside"),
        (Some(_), Area::Outside) => fl!("settings-source-note-om-outside"),
        (Some(_), Area::Unknown) => fl!("settings-source-note-om-unknown"),
    }
}

/// The label of the switch that lets the alerts of the provider of the
/// area come with the forecast of another provider, in English. The
/// settings page draws its message in the language in use.
#[cfg(test)]
pub const ALERTS_WITH_OTHER_SOURCES: &str = "Show US NWS alerts with other weather sources";

/// The same switch as the copied details of the About page name it, before
/// `on` or `off`.
pub const ALERTS_WITH_OTHER_SOURCES_COPIED: &str = "US NWS alerts with other sources";

/// The line under that switch, on and off, in the language in use. Both
/// end by saying that there are no alerts abroad, so that no one turns it
/// on to get them there.
pub fn alerts_with_other_sources_line(on: bool) -> String {
    if on {
        fl!("settings-switch-on")
    } else {
        fl!("settings-switch-off")
    }
}

/// Which answers an area check may use. A check that may send a request
/// carries the abandon flag of its job, so that no request is sent once
/// the job is dropped (see `UnlessAbandoned`).
pub enum Through<'a> {
    /// The point request of the round of the current place: a fresh kept
    /// answer serves, and a new answer is kept.
    Cache(&'a mut MemoryCache, &'a AtomicBool),
    /// The kept answers alone, with no request, as at start from the disk.
    Kept(&'a mut MemoryCache),
    /// A request of its own, whose answer is kept nowhere.
    Own(&'a AtomicBool),
}

/// The providers that places can choose from, with the check of the area
/// that decides the default.
#[derive(Clone)]
pub struct Providers {
    list: Vec<Arc<dyn Provider>>,
    /// The provider whose point request answers the area check; none when
    /// one provider serves every place and no area is asked.
    area: Option<Arc<nws::Nws>>,
}

impl Providers {
    /// The providers of the applet, each sending its requests through the
    /// real HTTP client.
    pub fn real() -> Providers {
        Providers::over(
            Box::new(RealTransport::new()),
            Box::new(RealTransport::new()),
        )
    }

    /// The providers of the applet over two transports: the first for the
    /// provider that also answers the area check, the second for the other.
    pub fn over(
        inside: Box<dyn crate::http::Transport>,
        outside: Box<dyn crate::http::Transport>,
    ) -> Providers {
        let checker = Arc::new(nws::Nws::new(inside));
        Providers {
            list: vec![
                checker.clone(),
                Arc::new(open_meteo::OpenMeteo::new(outside)),
            ],
            area: Some(checker),
        }
    }

    /// One provider for every place, whatever its source and area, and no
    /// area check: the tests drive the refresh this way with a provider of
    /// their own.
    #[cfg(test)]
    pub fn single(provider: Arc<dyn Provider>) -> Providers {
        Providers {
            list: vec![provider],
            area: None,
        }
    }

    /// Every provider, in a fixed order, whose index `of` gives.
    pub fn all(&self) -> &[Arc<dyn Provider>] {
        &self.list
    }

    /// The index of the provider that a new place with `source` asks
    /// first: the provider that the source names, or for the default the
    /// one whose point request decides the area, since the default asks
    /// it before any other. With one provider for every place, that one.
    pub fn asked_first(&self, source: Option<&str>) -> usize {
        let identity = chosen(source).unwrap_or(INSIDE);
        self.list
            .iter()
            .position(|p| p.identity() == identity)
            .unwrap_or(0)
    }

    /// The index of the provider whose point request answers the area
    /// check, when there is an area check.
    pub fn area_checker(&self) -> Option<usize> {
        (0..self.list.len()).find(|index| self.answers_area(*index))
    }

    /// The index in `all` of the provider of a place with this source and
    /// area, or none while the default waits for the area.
    pub fn of(&self, source: Option<&str>, area: Area) -> Option<usize> {
        if self.area.is_none() {
            return Some(0);
        }
        let identity = provider_of(source, area)?;
        self.list.iter().position(|p| p.identity() == identity)
    }

    /// The index in `all` of the provider whose alerts a place with this
    /// source and area gets, or none when the place gets no alerts. That
    /// provider can differ from the one of the forecast, so the alerts
    /// have their own requests and their own file. With one provider for
    /// every place, that provider gives the alerts when it has any.
    pub fn alerts_of(
        &self,
        source: Option<&str>,
        area: Area,
        with_other_sources: bool,
    ) -> Option<usize> {
        if self.area.is_none() {
            return self.list.first()?.alerts().map(|_| 0);
        }
        let forecast = provider_of(source, area)?;
        let identity = alert_provider_of(Some(forecast), area, with_other_sources)?;
        self.list.iter().position(|p| p.identity() == identity)
    }

    /// Where the alerts of a place with this source and area come from:
    /// the provider of its alerts, or, when it has a forecast provider but
    /// no alerts, the statement of why. With one provider for every place
    /// there is no other source to name, and a provider without alerts
    /// shows no statement.
    pub fn alert_source(
        &self,
        source: Option<&str>,
        area: Area,
        with_other_sources: bool,
    ) -> AlertSource {
        let Some(forecast) = self.of(source, area) else {
            return AlertSource::default();
        };
        match self.alerts_of(source, area, with_other_sources) {
            Some(index) => AlertSource {
                provider: Some(self.list[index].identity()),
                ..AlertSource::default()
            },
            None if self.area.is_none() => AlertSource::default(),
            None => {
                let identity = self.list[forecast].identity();
                AlertSource {
                    provider: None,
                    unsupported: Some(unsupported_statement(identity, area, with_other_sources)),
                    tooltip_line: Some(unsupported_line(identity)),
                }
            }
        }
    }

    /// Whether places are told apart by their area, so that an area not
    /// known is asked.
    pub fn checks_area(&self) -> bool {
        self.area.is_some()
    }

    /// Whether the provider at `index` is the one whose point request is
    /// the area check, so that its rounds answer the area too and the
    /// check of its place goes through the cache.
    pub fn answers_area(&self, index: usize) -> bool {
        self.area.is_some() && self.list.get(index).map(|p| p.identity()) == Some(INSIDE)
    }

    /// Whether a place with `source` has its area checked through the
    /// cache, as the point request of its own round: a place at the
    /// default, or at the provider that answers the check.
    pub fn checks_through_round(&self, source: Option<&str>) -> bool {
        source.is_none_or(|s| s == INSIDE)
    }

    /// Asks the area of `place`: inside or outside, or the error when the
    /// check got no answer that says.
    pub fn area(
        &self,
        place: &Place,
        now: Time,
        mut through: Through<'_>,
    ) -> Result<Area, ProviderError> {
        let Some(checker) = &self.area else {
            return Err(ProviderError::Data("no area check".to_owned()));
        };
        if let Through::Cache(cache, _) | Through::Kept(cache) = &mut through {
            cache.set_place(&place.text);
        }
        let inside = checker.area(place, now, through)?;
        Ok(if inside { Area::Inside } else { Area::Outside })
    }
}

/// The provider that the applet uses, over a transport of the test's own,
/// and the recorded rounds of Denver and Leadville that it asks for, so
/// that the tests of other modules run it without the network and without
/// naming the service.
#[cfg(test)]
pub(crate) mod recorded {
    pub(crate) use super::nws::recorded::{
        DENVER, DENVER_ALERTS, Desk, LEADVILLE, LEADVILLE_ALERTS, POINTS, denver_now,
    };

    /// The point request of London, which lies outside the area of the
    /// provider in use.
    pub(crate) const LONDON_POINTS: &str = "https://api.weather.gov/points/51.51,-0.13";

    /// The recorded 404 of a point request outside the provider's area.
    pub(crate) const OUTSIDE_404: &str = "nws/errors/points-outside-us";

    /// A 404 of a point request written by hand, whose body names a missing
    /// resource and not a place outside the area.
    pub(crate) const NOT_FOUND_404: &str = "nws-404/points-404-not-found";

    /// The recorded answer that never came: a request that timed out.
    pub(crate) const TIMEOUT: &str = "nws/hand/timeout";

    /// A recorded 429 of the provider in use, whose `Retry-After` asks for
    /// a wait of 600 s.
    pub(crate) const TOO_MANY_WAIT: &str = "nws/hand/too-many-429";

    /// A recorded 429 of the provider for places outside the area, whose
    /// `Retry-After` asks for a wait of 60 s.
    pub(crate) const OTHER_TOO_MANY_WAIT: &str = "om/hand/too-many-429";

    /// A recorded 503 of the provider in use with no `Retry-After`, which
    /// asks for no wait.
    pub(crate) const UNAVAILABLE: &str = "alerts/live/bad-point-503";

    /// The recorded forecast of Denver of the provider for places outside
    /// the area, which gives no alerts.
    pub(crate) const OTHER_DENVER: &str = "om/denver/forecast";

    /// The recorded forecast of London of the provider for places outside
    /// the area.
    pub(crate) const OTHER_LONDON: &str = "om/london/forecast";

    /// A recorded 503 of the alerts of the provider in use, whose
    /// `Retry-After` asks for a pause of 300 s after its date.
    pub(crate) const UNAVAILABLE_PAUSE: &str = "alerts/hand/unavailable-503";

    /// A recorded alert answer of the provider in use with one alert in it.
    pub(crate) const ALERTS_ONE: &str = "alerts/live/dallas-one";

    /// The cache file of the point answer, whose answer decides the area.
    pub(crate) const POINT_FILE: &str = "nws-points.json";

    /// The cache file of the alert answer.
    pub(crate) const ALERT_FILE: &str = "nws-alerts.json";

    /// The provider in use, sending its requests through `transport`.
    pub(crate) fn provider(
        transport: Box<dyn crate::http::Transport>,
    ) -> super::Arc<dyn super::Provider> {
        super::Arc::new(super::nws::Nws::new(transport))
    }
}

/// A complete model, for the tests of the code that holds or shows one.
#[cfg(test)]
pub fn sample_model() -> Forecast {
    nws::denver_model()
}

/// A second complete model, of a place in the mountains with snow, for the
/// tests that compare what the popup shows of two places.
#[cfg(test)]
pub fn second_sample_model() -> Forecast {
    nws::leadville_model()
}

/// The model of a recorded answer of the provider whose entries carry its
/// own words for each condition, a path under the test data such as
/// `om/london/forecast`, made at the moment the answer arrived, for the
/// tests of what the panel and the popup show of those words.
#[cfg(test)]
pub fn sample_model_with_own_words(file: &str) -> Forecast {
    open_meteo::recorded_model(file)
}

/// The alert list of a recorded alert answer, a path under the test data
/// read through the overlay of version 0.2, as if it had arrived at
/// `fetched_at`, for the tests of what the panel and the popup show of the
/// alerts.
#[cfg(test)]
pub fn sample_alerts_v02(file: &str, fetched_at: Time) -> AlertList {
    nws::recorded_alerts_v02(file, fetched_at)
}

/// Fetches the model of a place. The cache first forgets the answers of any
/// other place, so that a provider never reads an answer of the wrong one.
/// No request is sent once `abandoned` is set.
pub fn fetch(
    provider: &dyn Provider,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    abandoned: &AtomicBool,
) -> Result<Forecast, ProviderError> {
    cache.set_place(&place.text);
    provider.fetch(place, now, cache, abandoned)
}

/// Fetches the alerts of a place, after the cache has forgotten the answers
/// of any other place, as `fetch` does for the forecast.
pub fn fetch_alerts(
    provider: &dyn AlertProvider,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    abandoned: &AtomicBool,
) -> Result<AlertList, ProviderError> {
    cache.set_place(&place.text);
    provider.fetch_alerts(place, now, cache, abandoned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, read_tsv};

    // Each coordinate pair of the expected table gives its place text, with
    // 2 decimals, a trailing zero kept and no `-0.00`; the two numbers read
    // back from the text.
    #[test]
    fn each_coordinate_pair_gives_its_place_text() {
        let rows = read_tsv("expected/coordinates.tsv");
        assert!(rows.len() >= 12);
        for row in rows {
            let latitude: f64 = row["latitude"].parse().unwrap();
            let longitude: f64 = row["longitude"].parse().unwrap();
            let place = Place::new(latitude, longitude);
            assert_eq!(place.text, row["path"], "{latitude},{longitude}");
            let (lat_text, lon_text) = row["path"].split_once(',').unwrap();
            assert_eq!(place.latitude, lat_text.parse::<f64>().unwrap());
            assert_eq!(place.longitude, lon_text.parse::<f64>().unwrap());
        }
    }

    // The condition set has exactly the 41 names, each once, graupel, the
    // earlier twelve and the four that only the weather codes of a second
    // provider give among them, and each is written by its name.
    #[test]
    fn the_condition_set_has_exactly_its_values() {
        let names: Vec<&str> = Condition::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names, testing::CONDITIONS);
        assert!(names.contains(&"graupel"));
        assert!(testing::TWELVE_CONDITIONS.iter().all(|n| names.contains(n)));
        assert!(
            testing::CODE_ONLY_CONDITIONS
                .iter()
                .all(|n| names.contains(n))
        );
        for condition in Condition::ALL {
            let json = serde_json::to_value(condition).unwrap();
            assert_eq!(json, condition.name());
            assert_eq!(Condition::from_name(condition.name()), Some(condition));
        }
    }

    // The NWS provider has no words of its own for a condition: no hour,
    // day, period or current conditions of the Denver model hold any, and
    // the JSON form of the model has no key for them.
    #[test]
    fn a_model_of_nws_has_no_words_of_its_own_for_a_condition() {
        let model = nws::denver_model();
        assert_eq!(model.current.as_ref().unwrap().condition_text, None);
        let (hourly, daily) = (&model.hourly.entries, &model.daily);
        assert!(hourly.iter().all(|e| e.condition_text.is_none()));
        assert!(daily.entries.iter().all(|e| e.condition_text.is_none()));
        assert!(daily.periods.iter().all(|p| p.condition_text.is_none()));
        let json = serde_json::to_string(&model).unwrap();
        assert!(!json.contains("condition_text"));
    }

    // The age of the panel's data counts from the fetch of the current
    // conditions when there are any, is 0 when the clock is behind that
    // fetch, and counts from the hourly answer when there are no current
    // conditions; the freshness follows the same choice.
    #[test]
    fn age_and_freshness_come_from_the_current_conditions_else_the_hourly_answer() {
        let model = nws::denver_model();
        let current = model.current.clone().unwrap();
        assert_ne!(current.fetched_at, model.hourly.fetched_at);
        assert_ne!(current.fresh_until, model.hourly.fresh_until);
        let later = current.fetched_at.plus(125);
        assert_eq!(model.age_seconds(later), 125);
        assert_eq!(model.age_seconds(current.fetched_at.plus(-30)), 0);
        assert_eq!(model.fresh_until(), current.fresh_until);

        let model = Forecast {
            current: None,
            ..nws::denver_model()
        };
        assert_eq!(
            model.age_seconds(later),
            later.seconds_since(model.hourly.fetched_at)
        );
        assert_eq!(model.age_seconds(model.hourly.fetched_at.plus(-1)), 0);
        assert_eq!(model.fresh_until(), model.hourly.fresh_until);
    }

    /// A transport that gives every request one answer that the test built.
    struct Built(crate::http::Response);

    impl crate::http::Transport for Built {
        fn get(
            &self,
            _: &str,
            _: &[(&str, &str)],
        ) -> Result<crate::http::Response, crate::http::TransportError> {
            Ok(self.0.clone())
        }
    }

    /// The outcome of the area check of `place` over `transport`, and the
    /// error of the forecast of the provider in use, whose point request is
    /// the same.
    fn area_and_round(
        transport: impl Fn() -> Box<dyn crate::http::Transport>,
        place: &Place,
        now: Time,
    ) -> (Result<Area, ProviderError>, ProviderError) {
        let silent =
            || -> Box<dyn crate::http::Transport> { Box::new(testing::Scenario::new(&[])) };
        let kept_on = AtomicBool::new(false);
        let area = Providers::over(transport(), silent()).area(place, now, Through::Own(&kept_on));
        let providers = Providers::over(transport(), silent());
        let mut cache = MemoryCache::new();
        let round = fetch(
            providers.all()[0].as_ref(),
            place,
            now,
            &mut cache,
            &kept_on,
        );
        (area, round.unwrap_err())
    }

    // Each 404 to a point request of the expected table gives its expected
    // error and wait to the round of the provider in use, and the area
    // check gives outside only for the 404 of a place outside the area: the
    // other is a service error with the status 404 and no wait, which says
    // nothing of the area. Built 404s whose body is empty, is no JSON
    // object, names a missing resource while its title and detail speak of
    // the point, or names a problem type that only starts like the one of
    // a place outside are service errors too.
    #[test]
    fn only_the_404_of_a_place_outside_the_area_puts_it_outside() {
        let rows = read_tsv("expected/points-404.tsv");
        assert_eq!(rows.len(), 2);
        for row in rows {
            let name = row["file"].strip_suffix(".json").unwrap().to_owned();
            let url = testing::recorded(&name).meta["url"].clone();
            let (latitude, longitude) = url.rsplit_once('/').unwrap().1.split_once(',').unwrap();
            let place = Place::new(latitude.parse().unwrap(), longitude.parse().unwrap());
            let transport = || -> Box<dyn crate::http::Transport> {
                Box::new(testing::Scenario::new(&[(url.as_str(), name.as_str())]))
            };
            let now = Time::from_unix(testing::dated(&name));
            let (area, round) = area_and_round(transport, &place, now);
            assert_eq!(round.kind(), row["error"], "{name}");
            let wait = round.wait_seconds().map(|w| w.to_string());
            assert_eq!(wait.unwrap_or_default(), row["retry_after_s"], "{name}");
            if row["error"] == "not_covered" {
                assert_eq!(area, Ok(Area::Outside), "{name}");
            } else {
                assert_eq!(row["status"], "404");
                let service = ProviderError::Service {
                    status: 404,
                    wait_seconds: None,
                };
                assert_eq!(round, service, "{name}");
                assert_eq!(area, Err(service), "{name}");
            }
        }

        let problem = |kind: &str, title: &str, detail: &str| {
            serde_json::json!({"type": kind, "title": title, "status": 404, "detail": detail})
                .to_string()
        };
        let outside = "https://api.weather.gov/problems/InvalidPoint";
        let bodies = [
            String::new(),
            "[\"InvalidPoint\"]".to_owned(),
            problem(
                "https://api.weather.gov/problems/NotFound",
                "Data Unavailable For Requested Point",
                "InvalidPoint",
            ),
            problem(&format!("{outside}X"), "Not Found", "Not Found"),
        ];
        let place = Place::new(39.74, -104.99);
        let now = Time::from_unix(testing::dated(recorded::NOT_FOUND_404));
        for body in bodies {
            let response = crate::http::Response {
                status: 404,
                headers: Vec::new(),
                body: body.clone().into_bytes(),
                received_at: now,
            };
            let transport =
                || -> Box<dyn crate::http::Transport> { Box::new(Built(response.clone())) };
            let (area, round) = area_and_round(transport, &place, now);
            let service = ProviderError::Service {
                status: 404,
                wait_seconds: None,
            };
            assert_eq!(round, service, "{body}");
            assert_eq!(area, Err(service), "{body}");
        }
    }

    // The provider in use names itself with its fixed identity text. It is
    // built over a transport that never answers, since only its name is read.
    #[test]
    fn the_provider_in_use_has_its_identity() {
        let providers = crate::test_provider::silent_providers();
        assert_eq!(providers.all()[0].identity(), "nws");
    }
}
