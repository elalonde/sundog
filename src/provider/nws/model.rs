//! Making the forecast model from the answers of one NWS round.
//!
//! A round asks, in order: the point (which names the grid and the URLs of
//! the rest), the 12-hour forecast, the hourly forecast, the raw grid data,
//! the list of nearby stations, and the latest observation of those
//! stations. The first three are required; without the others the model is
//! made without what they would give.

use super::condition::condition;
use super::grid::Grid;
use super::quantity::{Kind, compass, period_speed, period_temperature, quantity};
use super::request::{self, on_origin};
use crate::provider::{
    Answer, Condition, Current, Daily, DailyEntry, Forecast, ForecastPeriod, HourlyEntry,
    ProviderError, Series, Source,
};
use crate::time::{OffsetTime, Time, parse_iso};
use serde_json::{Map, Value};

/// How old an observation may be and still count as the current weather.
/// Stations that report rarely, or that stopped, would otherwise show a
/// temperature from hours ago as if it were now.
const OBSERVATION_MAX_AGE_SECONDS: i64 = 2 * 3600;

/// How many stations of the list a round asks, at most.
pub const STATIONS_KEPT: usize = 3;

fn data_error(what: &str) -> ProviderError {
    ProviderError::Data(what.to_owned())
}

/// Parses a body that must be a JSON object, and gives its `properties`.
fn properties(body: &[u8], what: &str) -> Result<Map<String, Value>, ProviderError> {
    let value: Value =
        serde_json::from_slice(body).map_err(|e| data_error(&format!("{what}: {e}")))?;
    match value {
        Value::Object(mut object) => match object.remove("properties") {
            Some(Value::Object(properties)) => Ok(properties),
            _ => Err(data_error(&format!("{what}: no properties"))),
        },
        _ => Err(data_error(&format!("{what}: not an object"))),
    }
}

/// Reads a time that the answer must give; one that is missing or has no
/// offset is a data error.
fn required_time(value: &Value, what: &str) -> Result<OffsetTime, ProviderError> {
    value
        .as_str()
        .and_then(parse_iso)
        .ok_or_else(|| data_error(&format!("{what}: no time with an offset")))
}

/// What the round keeps of the point answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Points {
    pub forecast: String,
    pub forecast_hourly: String,
    pub forecast_grid_data: String,
    pub observation_stations: String,
    pub time_zone: Option<String>,
    /// `<city>, <state>` of the town that NWS names as near the point.
    pub nearby: Option<String>,
}

impl Points {
    /// Reads the point answer. The four URLs are required, since the round
    /// cannot go on without them, and each has to be on the NWS server, so
    /// that an answer cannot send the applet's requests to another one.
    pub fn read(body: &[u8]) -> Result<Points, ProviderError> {
        let p = properties(body, "points")?;
        let url = |key: &str| {
            let url = p
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| data_error(&format!("points: no {key}")))?;
            if !on_origin(url) {
                return Err(data_error(&format!("points: {key} on another server")));
            }
            Ok(url.to_owned())
        };
        let town = &p.get("relativeLocation").unwrap_or(&Value::Null)["properties"];
        let nearby = match (town["city"].as_str(), town["state"].as_str()) {
            (Some(city), Some(state)) => Some(format!("{city}, {state}")),
            _ => None,
        };
        Ok(Points {
            forecast: url("forecast")?,
            forecast_hourly: url("forecastHourly")?,
            forecast_grid_data: url("forecastGridData")?,
            observation_stations: url("observationStations")?,
            time_zone: p.get("timeZone").and_then(Value::as_str).map(str::to_owned),
            nearby,
        })
    }
}

/// The first stations of the station list, in order, as the round asks
/// them. A list that cannot be read gives none.
pub fn stations(body: &[u8]) -> Vec<String> {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    let features = value["features"].as_array().map_or(&[][..], Vec::as_slice);
    features
        .iter()
        .take(STATIONS_KEPT)
        .filter_map(|f| f["properties"]["stationIdentifier"].as_str())
        .map(str::to_owned)
        .collect()
}

/// One period of either forecast, with its fields in the model's units.
#[derive(Clone, Debug)]
struct Period {
    start: OffsetTime,
    end: OffsetTime,
    is_day: bool,
    condition: Condition,
    temperature_c: Option<f64>,
    wind_speed_kmh: Option<f64>,
    wind_direction_deg: Option<f64>,
    wind_gust_kmh: Option<f64>,
    humidity_pct: Option<f64>,
    precip_chance_pct: Option<f64>,
    dew_point_c: Option<f64>,
    /// The period's name, such as `Tuesday Night`.
    name: Option<String>,
    /// The short words for the period, such as `Mostly Sunny`.
    short: Option<String>,
    /// The text forecast of the period.
    detailed: Option<String>,
}

/// A text field of a period as NWS gives it, or nothing when it is missing,
/// not a text, or blank: a blank text would show as an empty line.
fn period_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
}

/// A forecast answer: when it was issued, and its periods in answer order.
#[derive(Clone, Debug)]
struct Periods {
    issued_at: Option<Time>,
    periods: Vec<Period>,
}

impl Periods {
    /// Reads the 12-hour or the hourly forecast. The periods, each with its
    /// start, end and day flag, are required; every other field may be
    /// absent.
    fn read(body: &[u8], what: &str) -> Result<Periods, ProviderError> {
        let p = properties(body, what)?;
        let given = |key: &str| p.get(key).filter(|v| !v.is_null());
        let issued = given("updateTime").or_else(|| given("generatedAt"));
        let issued_at = match issued {
            Some(time) => Some(required_time(time, what)?.time),
            None => None,
        };
        let list = p
            .get("periods")
            .and_then(Value::as_array)
            .ok_or_else(|| data_error(&format!("{what}: no periods")))?;
        let periods = list
            .iter()
            .map(|period| Period::read(period, what))
            .collect::<Result<_, _>>()?;
        Ok(Periods { issued_at, periods })
    }
}

impl Period {
    fn read(period: &Value, what: &str) -> Result<Period, ProviderError> {
        let start = required_time(&period["startTime"], what)?;
        let end = required_time(&period["endTime"], what)?;
        let is_day = period["isDaytime"]
            .as_bool()
            .ok_or_else(|| data_error(&format!("{what}: a period without isDaytime")))?;
        let (condition, _) = condition(period["icon"].as_str(), period["shortForecast"].as_str());
        Ok(Period {
            start,
            end,
            is_day,
            condition,
            temperature_c: period_temperature(period),
            wind_speed_kmh: period_speed(period, "windSpeed"),
            wind_direction_deg: period["windDirection"].as_str().and_then(compass),
            wind_gust_kmh: period_speed(period, "windGust"),
            humidity_pct: quantity(&period["relativeHumidity"], Kind::Percent),
            precip_chance_pct: quantity(&period["probabilityOfPrecipitation"], Kind::Percent),
            dew_point_c: quantity(&period["dewpoint"], Kind::Temperature),
            name: period_text(&period["name"]),
            short: period_text(&period["shortForecast"]),
            detailed: period_text(&period["detailedForecast"]),
        })
    }
}

/// The latest observation of a station.
#[derive(Clone, Debug)]
struct Observation {
    timestamp: Option<Time>,
    icon: Option<String>,
    text: Option<String>,
    /// Whether the weather the station reports holds graupel without a
    /// thunderstorm (see `present_graupel`).
    graupel: bool,
    temperature_c: Option<f64>,
    wind_chill_c: Option<f64>,
    heat_index_c: Option<f64>,
    wind_speed_kmh: Option<f64>,
    wind_direction_deg: Option<f64>,
    wind_gust_kmh: Option<f64>,
    humidity_pct: Option<f64>,
}

impl Observation {
    /// Reads an observation answer. An answer that cannot be read gives
    /// nothing, and the round asks the next station.
    fn read(body: &[u8]) -> Option<Observation> {
        let p = properties(body, "observation").ok()?;
        let get = |key: &str| p.get(key).unwrap_or(&Value::Null);
        let text = |key: &str| get(key).as_str().map(str::to_owned);
        Some(Observation {
            timestamp: get("timestamp")
                .as_str()
                .and_then(parse_iso)
                .map(|t| t.time),
            icon: text("icon"),
            text: text("textDescription"),
            graupel: present_graupel(get("presentWeather")),
            temperature_c: quantity(get("temperature"), Kind::Temperature),
            wind_chill_c: quantity(get("windChill"), Kind::Temperature),
            heat_index_c: quantity(get("heatIndex"), Kind::Temperature),
            wind_speed_kmh: quantity(get("windSpeed"), Kind::Speed),
            wind_direction_deg: quantity(get("windDirection"), Kind::Angle),
            wind_gust_kmh: quantity(get("windGust"), Kind::Speed),
            humidity_pct: quantity(get("relativeHumidity"), Kind::Percent),
        })
    }

    /// The condition that the observation gives by itself, and day or night
    /// when its icon link says: graupel by its present weather, else the
    /// condition that its icon link and its text give together. The present
    /// weather comes first because NWS draws an observation with graupel by
    /// another icon code. `Unknown` leaves the choice to the forecast of the
    /// hour.
    fn own_condition(&self) -> (Condition, Option<bool>) {
        let (from_link_or_text, is_day) = condition(self.icon.as_deref(), self.text.as_deref());
        if self.graupel {
            (Condition::Graupel, is_day)
        } else {
            (from_link_or_text, is_day)
        }
    }

    /// An observation stands for the weather now when it has a temperature
    /// and was measured at most two hours before now.
    fn usable(&self, now: Time) -> bool {
        self.temperature_c.is_some()
            && self
                .timestamp
                .is_some_and(|t| now.seconds_since(t) <= OBSERVATION_MAX_AGE_SECONDS)
    }
}

/// Whether the present weather of an observation says graupel. NWS gives it
/// as a list of the decoded weather groups of the station's report, where
/// the group for small hail or snow pellets, which is graupel, has the
/// `weather` `snow_pellets`. A thunderstorm with graupel stays a
/// thunderstorm, so an item `thunderstorms` beside it gives no graupel.
/// Only `weather` counts: intensity, modifier and vicinity change nothing.
/// A list that is missing or of another type, and an item that is not an
/// object, say nothing.
fn present_graupel(present: &Value) -> bool {
    let Some(items) = present.as_array() else {
        return false;
    };
    let weather: Vec<&str> = items
        .iter()
        .filter_map(|item| item.as_object()?.get("weather")?.as_str())
        .collect();
    weather.contains(&"snow_pellets") && !weather.contains(&"thunderstorms")
}

/// The condition that a recorded observation gives by itself, or `None`
/// where the forecast of the current hour decides.
#[cfg(test)]
pub fn observation_condition(body: &[u8]) -> Option<Condition> {
    let (condition, _) = Observation::read(body)?.own_condition();
    (condition != Condition::Unknown).then_some(condition)
}

/// The answers of one round, as the round has them. The optional ones are
/// `None` when their request failed; `observations` holds the answers of
/// the stations asked, in the order of the station list.
pub struct Round<'a> {
    pub points: &'a Answer,
    pub forecast: &'a Answer,
    pub hourly: &'a Answer,
    pub griddata: Option<&'a Answer>,
    pub observations: Vec<(String, &'a Answer)>,
}

/// Whether an observation answer gives the current weather at `now`, so
/// that the round can stop asking further stations.
pub fn usable_observation(body: &[u8], now: Time) -> bool {
    Observation::read(body).is_some_and(|o| o.usable(now))
}

/// Checks that a successful answer reads as an answer of its kind, before
/// the round uses it or keeps it. The point and the two forecasts need the
/// fields that the model cannot do without. An observation needs its
/// `properties`, and an alert answer a list `features`; the items of that
/// list are never a reason to refuse it. The grid and the list of stations
/// need only to be a JSON object, since every field the model takes from
/// them may be absent.
pub fn check(kind: request::Kind, body: &[u8]) -> Result<(), ProviderError> {
    match kind {
        request::Kind::Points => Points::read(body).map(drop),
        request::Kind::Forecast | request::Kind::Hourly => {
            Periods::read(body, kind.name()).map(drop)
        }
        request::Kind::Observation => properties(body, "observation").map(drop),
        request::Kind::Griddata | request::Kind::Stations => {
            match serde_json::from_slice::<Value>(body) {
                Ok(Value::Object(_)) => Ok(()),
                _ => Err(data_error(&format!("{}: not an object", kind.name()))),
            }
        }
        request::Kind::Alerts => super::alerts::check(body),
    }
}

/// The problem type that NWS names in the body of its 404 to the point
/// request of a place outside the area it covers.
const OUTSIDE_PROBLEM: &str = "https://api.weather.gov/problems/InvalidPoint";

/// Whether the body of a 404 to the point request says that the place lies
/// outside the area of NWS: a JSON object whose `type` is exactly that
/// problem type. Any other 404 may be a fault of the service or of
/// something between, and taking it as outside would move a US place to
/// another provider and keep it there.
pub fn outside_area(body: &[u8]) -> bool {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(object)) => object.get("type") == Some(&Value::from(OUTSIDE_PROBLEM)),
        _ => false,
    }
}

/// Makes the model of a place at `now` from the answers of a round. A
/// required answer that cannot be read is a data error; an optional one
/// that cannot be read is left out.
pub fn make_model(now: Time, round: &Round<'_>) -> Result<Forecast, ProviderError> {
    let points = Points::read(&round.points.body)?;
    let twelve_hour = Periods::read(&round.forecast.body, "forecast")?;
    let hourly = Periods::read(&round.hourly.body, "hourly")?;
    let grid = round
        .griddata
        .and_then(|answer| serde_json::from_slice::<Value>(&answer.body).ok())
        .filter(Value::is_object)
        .map(|body| Grid::read(&body))
        .unwrap_or_default();

    let hourly_entries: Vec<HourlyEntry> = hourly
        .periods
        .iter()
        .filter(|p| p.end.time > now)
        .map(|p| hourly_entry(p, &grid))
        .collect();
    let daily_entries = daily_entries(&twelve_hour.periods, &hourly.periods, &grid, now);

    let observation = round.observations.iter().find_map(|(station, answer)| {
        let observation = Observation::read(&answer.body)?;
        observation
            .usable(now)
            .then(|| (station.clone(), observation, *answer))
    });
    let current_hour = hourly_entries
        .iter()
        .find(|e| e.start <= now && now < e.end);
    let current = match (observation, current_hour) {
        (Some((station, observation, answer)), hour) => {
            Some(observed(station, &observation, answer, hour))
        }
        (None, Some(hour)) => Some(Current {
            source: Source::Forecast,
            station: None,
            time: hour.start,
            fetched_at: round.hourly.fetched_at,
            fresh_until: round.hourly.fresh_until,
            is_day: hour.is_day,
            condition: hour.condition,
            condition_text: None,
            temperature_c: hour.temperature_c,
            feels_like_c: hour.feels_like_c,
            wind_speed_kmh: hour.wind_speed_kmh,
            wind_direction_deg: hour.wind_direction_deg,
            wind_gust_kmh: hour.wind_gust_kmh,
            humidity_pct: hour.humidity_pct,
            precip_chance_pct: hour.precip_chance_pct,
            snow_mm: hour.snow_mm,
        }),
        (None, None) => None,
    };

    Ok(Forecast {
        now,
        time_zone: points.time_zone,
        nearby: points.nearby,
        current,
        hourly: Series {
            issued_at: hourly.issued_at,
            fetched_at: round.hourly.fetched_at,
            fresh_until: round.hourly.fresh_until,
            entries: hourly_entries,
        },
        daily: Daily {
            issued_at: twelve_hour.issued_at,
            fetched_at: round.forecast.fetched_at,
            fresh_until: round.forecast.fresh_until,
            entries: daily_entries,
            periods: periods_ahead(&twelve_hour.periods, now),
        },
    })
}

/// Each period of the 12-hour forecast that ends after now, in the order
/// of the answer, with its own name, words and values. A period that ends
/// exactly at now is over.
fn periods_ahead(periods: &[Period], now: Time) -> Vec<ForecastPeriod> {
    periods
        .iter()
        .filter(|p| p.end.time > now)
        .map(|p| ForecastPeriod {
            name: p.name.clone(),
            made_name: None,
            start: p.start.time,
            end: p.end.time,
            is_day: p.is_day,
            condition: p.condition,
            condition_text: None,
            short_text: p.short.clone(),
            temperature_c: p.temperature_c,
            precip_chance_pct: p.precip_chance_pct,
        })
        .collect()
}

/// An hourly entry: the period's own fields, with the feels-like
/// temperature and the amounts of snow and of all precipitation from the
/// grid, and the gust, the humidity and the dew point from the grid when
/// the period lacks them.
///
/// An amount of the grid covers an interval of several hours, so each
/// hour gets only its share of it; a whole 6-hour amount in each of its
/// hours would count the same precipitation six times.
fn hourly_entry(p: &Period, grid: &Grid) -> HourlyEntry {
    let (start, end) = (p.start.time, p.end.time);
    HourlyEntry {
        start,
        end,
        is_day: p.is_day,
        condition: p.condition,
        // The service's words of a period are kept as its short text; the
        // words shown for the condition stay the applet's own, so no entry
        // of this provider has words of its condition.
        condition_text: None,
        temperature_c: p.temperature_c,
        feels_like_c: grid.apparent_temperature.at(start),
        wind_speed_kmh: p.wind_speed_kmh,
        wind_direction_deg: p.wind_direction_deg,
        wind_gust_kmh: p.wind_gust_kmh.or_else(|| grid.wind_gust.at(start)),
        humidity_pct: p.humidity_pct.or_else(|| grid.relative_humidity.at(start)),
        precip_chance_pct: p.precip_chance_pct,
        snow_mm: grid.snowfall_amount.amount_over(start, end),
        dew_point_c: p.dew_point_c.or_else(|| grid.dewpoint.at(start)),
        precip_mm: grid.quantitative_precipitation.amount_over(start, end),
        // The service's words for the hour go here and not into
        // `condition_text`, which would replace the applet's words for the
        // condition in the hours card, the tooltip and the days.
        short_text: p.short.clone(),
    }
}

/// One daily entry per daytime period of the 12-hour forecast, with the
/// night that follows it.
///
/// The night of a day is the very next period when that is a night period
/// that does not start before the day ends. A night that comes before the
/// first day (tonight, in the evening) belongs to no day, so the low of the
/// night before is never shown as the low of the day after.
fn daily_entries(periods: &[Period], hourly: &[Period], grid: &Grid, now: Time) -> Vec<DailyEntry> {
    let mut entries = Vec::new();
    for (i, day) in periods.iter().enumerate() {
        if !day.is_day {
            continue;
        }
        let night = periods
            .get(i + 1)
            .filter(|next| !next.is_day && next.start.time >= day.end.time);
        // The entry starts with its day and ends with its night, if any; the
        // day period alone bounds the values that are the day's own.
        let (start, day_end) = (day.start.time, day.end.time);
        let entry_end = night.map_or(day_end, |n| n.end.time);
        if entry_end <= now {
            continue;
        }
        let humidities: Vec<f64> = hourly
            .iter()
            .filter(|h| start <= h.start.time && h.start.time < day_end)
            .filter_map(|h| h.humidity_pct)
            .collect();
        let humidity_pct = (!humidities.is_empty())
            .then(|| humidities.iter().sum::<f64>() / humidities.len() as f64);
        let precip_chance_pct = match (
            day.precip_chance_pct,
            night.and_then(|n| n.precip_chance_pct),
        ) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        entries.push(DailyEntry {
            date: day.start.local_date(),
            start,
            end: entry_end,
            condition: day.condition,
            condition_text: None,
            temp_high_c: day.temperature_c,
            temp_low_c: night.and_then(|n| n.temperature_c),
            feels_like_high_c: grid.apparent_temperature.max_over(start, day_end),
            feels_like_low_c: night
                .and_then(|n| grid.apparent_temperature.min_over(n.start.time, n.end.time)),
            wind_speed_kmh: day.wind_speed_kmh,
            wind_direction_deg: day.wind_direction_deg,
            wind_gust_kmh: day
                .wind_gust_kmh
                .or_else(|| grid.wind_gust.max_over(start, day_end)),
            humidity_pct,
            precip_chance_pct,
            snow_mm: grid.snowfall_amount.amount_over(start, entry_end),
            day_text: day.detailed.clone(),
            night_text: night.and_then(|n| n.detailed.clone()),
            night_name: night.and_then(|n| n.name.clone()),
        });
    }
    entries
}

/// The current conditions from a usable observation, with the fields it
/// lacks taken from the forecast of the current hour.
fn observed(
    station: String,
    o: &Observation,
    answer: &Answer,
    hour: Option<&HourlyEntry>,
) -> Current {
    let (own_condition, link_is_day) = o.own_condition();
    let condition = match (own_condition, hour) {
        (Condition::Unknown, Some(hour)) => hour.condition,
        (condition, _) => condition,
    };
    let from_hour = |field: fn(&HourlyEntry) -> Option<f64>| hour.and_then(field);
    Current {
        source: Source::Observation,
        station: Some(station),
        time: o.timestamp.unwrap_or(answer.fetched_at),
        fetched_at: answer.fetched_at,
        fresh_until: answer.fresh_until,
        is_day: link_is_day.or(hour.map(|h| h.is_day)).unwrap_or(true),
        condition,
        condition_text: None,
        temperature_c: o.temperature_c,
        feels_like_c: o.wind_chill_c.or(o.heat_index_c).or(o.temperature_c),
        wind_speed_kmh: o.wind_speed_kmh.or_else(|| from_hour(|h| h.wind_speed_kmh)),
        wind_direction_deg: o
            .wind_direction_deg
            .or_else(|| from_hour(|h| h.wind_direction_deg)),
        wind_gust_kmh: o.wind_gust_kmh,
        humidity_pct: o.humidity_pct.or_else(|| from_hour(|h| h.humidity_pct)),
        precip_chance_pct: from_hour(|h| h.precip_chance_pct),
        snow_mm: from_hour(|h| h.snow_mm),
    }
}

#[cfg(test)]
mod tests {
    use super::present_graupel;
    use serde_json::json;

    // The present weather of an observation comes from the network, so
    // any value can stand there. A value that is not a list, an empty
    // list, and items that are not objects or whose `weather` is not a
    // text say nothing, and none of them makes the check panic; the one
    // item with `snow_pellets` beside them still gives graupel.
    #[test]
    fn present_weather_of_any_type_gives_graupel_only_from_snow_pellets() {
        for value in [
            json!(null),
            json!("snow_pellets"),
            json!({"weather": "snow_pellets"}),
            json!([]),
            json!([7, "snow_pellets", null, {"weather": 7}, {"intensity": "light"}]),
        ] {
            assert!(!present_graupel(&value), "{value}");
        }
        assert!(present_graupel(&json!([
            7,
            "snow_pellets",
            {"weather": 7},
            {"weather": "snow_pellets"},
        ])));
        assert!(!present_graupel(&json!([
            {"weather": "snow_pellets"},
            {"weather": "thunderstorms"},
        ])));
    }
}
