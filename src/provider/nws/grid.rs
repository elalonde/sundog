//! The raw grid data of NWS: layers of values, each valid over a time
//! interval, from which the provider takes what the two forecasts lack (the
//! feels-like temperature, the amounts of snow and of all precipitation,
//! and often the gust, the humidity and the dew point).

use super::quantity::{Kind, convert};
use crate::time::{Time, parse_duration, parse_iso};
use serde_json::Value;

/// One layer of the grid: values over intervals, start included and end
/// excluded, in the order of the answer, already in the model's units.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    values: Vec<(Time, Time, f64)>,
}

/// The six layers the model uses. A layer that the answer lacks is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub apparent_temperature: Layer,
    pub wind_gust: Layer,
    pub snowfall_amount: Layer,
    pub relative_humidity: Layer,
    pub dewpoint: Layer,
    /// All precipitation as liquid water, rain, snow and ice together.
    pub quantitative_precipitation: Layer,
}

/// Reads a `validTime` of the form `<start>/<duration>` into its interval.
/// Other forms (`<start>/<end>`, `<duration>/<end>`, `NOW`, durations in
/// years, months or weeks, a start without an offset) give nothing. An
/// empty interval gives nothing too, since it holds no moment and has no
/// length to share an amount over.
fn interval(valid_time: &str) -> Option<(Time, Time)> {
    let (start, duration) = valid_time.split_once('/')?;
    let start = parse_iso(start)?.time;
    let seconds = parse_duration(duration)?;
    (seconds > 0).then(|| (start, start.plus(seconds)))
}

impl Layer {
    /// Reads `properties.<name>` of a grid answer. Each value is converted
    /// with the layer's unit; a value that is null, in a unit outside the
    /// kind, or with a `validTime` of another form is skipped, and the rest
    /// of the layer is kept.
    fn read(properties: &Value, name: &str, kind: Kind) -> Layer {
        let layer = &properties[name];
        let uom = layer["uom"].as_str().unwrap_or("");
        let values = layer["values"].as_array().map_or(&[][..], Vec::as_slice);
        let values = values
            .iter()
            .filter_map(|v| {
                let (start, end) = interval(v["validTime"].as_str()?)?;
                // `as_f64` gives a number only for a JSON number, never for a string.
                let number = v["value"].as_f64()?;
                Some((start, end, convert(uom, number, kind)?))
            })
            .collect();
        Layer { values }
    }

    /// The value of the first interval that holds `moment`.
    pub fn at(&self, moment: Time) -> Option<f64> {
        self.values
            .iter()
            .find(|(start, end, _)| *start <= moment && moment < *end)
            .map(|(_, _, value)| *value)
    }

    fn overlapping(&self, start: Time, end: Time) -> impl Iterator<Item = &(Time, Time, f64)> {
        self.values
            .iter()
            .filter(move |(s, e, _)| *s < end && *e > start)
    }

    /// The largest value whose interval overlaps [start, end).
    pub fn max_over(&self, start: Time, end: Time) -> Option<f64> {
        self.overlapping(start, end).map(|v| v.2).reduce(f64::max)
    }

    /// The smallest value whose interval overlaps [start, end).
    pub fn min_over(&self, start: Time, end: Time) -> Option<f64> {
        self.overlapping(start, end).map(|v| v.2).reduce(f64::min)
    }

    /// The amount that falls over [start, end), for a layer of amounts such
    /// as snowfall or all precipitation: each amount is spread evenly over
    /// its interval, and the span gets the share of each interval that lies
    /// in it.
    ///
    /// Nothing is known before the layer's first start or from its last end
    /// on, so a span that starts there has no amount. Between the two, a gap
    /// in the layer means that nothing falls, so a span with no interval
    /// gets 0. A span that starts inside and ends after the layer gets the
    /// amount of its covered part, so that the last day keeps its amount
    /// when the layer ends an hour before the day does.
    pub fn amount_over(&self, start: Time, end: Time) -> Option<f64> {
        let first = self.values.iter().map(|v| v.0).min()?;
        let last = self.values.iter().map(|v| v.1).max()?;
        if start < first || start >= last {
            return None;
        }
        let sum = self
            .overlapping(start, end)
            .map(|(s, e, value)| {
                let inside = end.min(*e).seconds_since(start.max(*s)) as f64;
                let length = e.seconds_since(*s) as f64;
                value * (inside / length)
            })
            .sum();
        Some(sum)
    }
}

impl Grid {
    /// Reads the six layers from a grid answer's body.
    pub fn read(body: &Value) -> Grid {
        let properties = &body["properties"];
        Grid {
            apparent_temperature: Layer::read(properties, "apparentTemperature", Kind::Temperature),
            wind_gust: Layer::read(properties, "windGust", Kind::Speed),
            snowfall_amount: Layer::read(properties, "snowfallAmount", Kind::Length),
            relative_humidity: Layer::read(properties, "relativeHumidity", Kind::Percent),
            dewpoint: Layer::read(properties, "dewpoint", Kind::Temperature),
            quantitative_precipitation: Layer::read(
                properties,
                "quantitativePrecipitation",
                Kind::Length,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::time_of as t;
    use serde_json::json;

    fn snow(values: Value) -> Layer {
        let body =
            json!({"properties": {"snowfallAmount": {"uom": "wmoUnit:mm", "values": values}}});
        Grid::read(&body).snowfall_amount
    }

    // A value with a time of another form, a null value or a value that is
    // not a number is skipped, and the rest of the layer is kept.
    #[test]
    fn values_of_other_forms_are_skipped_and_the_rest_kept() {
        let layer = snow(json!([
            {"validTime": "2026-11-24T00:00:00+00:00/PT6H", "value": 6.0},
            {"validTime": "2026-11-24T06:00:00+00:00/2026-11-24T12:00:00+00:00", "value": 1.0},
            {"validTime": "PT6H/2026-11-24T12:00:00+00:00", "value": 1.0},
            {"validTime": "NOW/PT6H", "value": 1.0},
            {"validTime": "2026-11-24T06:00:00+00:00/P1M", "value": 1.0},
            {"validTime": "2026-11-24T06:00:00+00:00/P1W", "value": 1.0},
            {"validTime": "2026-11-24T06:00:00/PT6H", "value": 1.0},
            {"validTime": "2026-11-24T06:00:00+00:00/PT6H", "value": null},
            {"validTime": "2026-11-24T06:00:00+00:00/PT6H", "value": "1"},
            {"validTime": "2026-11-24T12:00:00+00:00/PT6H", "value": 3.0},
        ]));
        assert_eq!(layer.values.len(), 2);
        assert_eq!(layer.at(t("2026-11-24T05:59:59Z")), Some(6.0));
        assert_eq!(layer.at(t("2026-11-24T06:00:00Z")), None);
        assert_eq!(layer.at(t("2026-11-24T12:00:00Z")), Some(3.0));
    }

    // An amount is shared over its interval: an hour of a 6-hour amount of
    // 6 mm is 1 mm; a gap between intervals is 0; a span that starts before
    // the layer or at or after its end has no amount; a span that starts
    // inside and runs past the end keeps its covered part.
    #[test]
    fn an_amount_is_shared_over_its_interval() {
        let layer = snow(json!([
            {"validTime": "2026-11-24T00:00:00+00:00/PT6H", "value": 6.0},
            {"validTime": "2026-11-24T12:00:00+00:00/PT6H", "value": 3.0},
        ]));
        let amount = |a, b| layer.amount_over(t(a), t(b));
        assert_eq!(
            amount("2026-11-24T01:00:00Z", "2026-11-24T02:00:00Z"),
            Some(1.0)
        );
        assert_eq!(
            amount("2026-11-24T05:00:00Z", "2026-11-24T13:00:00Z"),
            Some(1.5)
        );
        assert_eq!(
            amount("2026-11-24T07:00:00Z", "2026-11-24T08:00:00Z"),
            Some(0.0)
        );
        assert_eq!(
            amount("2026-11-24T17:00:00Z", "2026-11-25T17:00:00Z"),
            Some(0.5)
        );
        assert_eq!(amount("2026-11-23T23:00:00Z", "2026-11-24T02:00:00Z"), None);
        assert_eq!(amount("2026-11-24T18:00:00Z", "2026-11-24T19:00:00Z"), None);
        assert_eq!(
            snow(json!([])).amount_over(t("2026-11-24T01:00:00Z"), t("2026-11-24T02:00:00Z")),
            None
        );
    }
}
