//! Reading the numbers of an NWS answer into the units of the model.
//!
//! NWS writes a quantity as an object with a unit code and a value, such as
//! `{"unitCode": "wmoUnit:degC", "value": -3.9}`. A forecast period may also
//! come in an older plain form, with a bare temperature number and its unit
//! letter, and wind speeds as text such as `5 to 10 mph`. Both forms give
//! the same model. Anything that cannot be read with certainty is absent,
//! never 0, so that the view shows a gap instead of a wrong number.

use crate::units;
use serde_json::Value;

/// What a quantity measures, which decides the units it may come in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In °C.
    Temperature,
    /// In km/h.
    Speed,
    /// In mm.
    Length,
    Percent,
    /// In degrees.
    Angle,
}

/// The unit code proper: the text after the last `:`, so that every
/// namespace NWS may use (`wmoUnit:`, `wmo:`, `nwsUnit:`, `uc:` or none)
/// reads the same.
fn unit_of(unit_code: &str) -> &str {
    unit_code.rsplit(':').next().unwrap_or(unit_code)
}

/// Converts a number in the given unit code to the model's unit for its
/// kind. A unit that does not belong to the kind, or that is not one of the
/// units the provider knows, gives nothing.
pub fn convert(unit_code: &str, number: f64, kind: Kind) -> Option<f64> {
    let value = match (kind, unit_of(unit_code)) {
        (Kind::Temperature, "degC") => number,
        (Kind::Temperature, "degF") => units::f_to_c(number),
        (Kind::Speed, "km_h-1") => number,
        (Kind::Speed, "m_s-1") => units::ms_to_kmh(number),
        (Kind::Speed, "kn") => units::kn_to_kmh(number),
        (Kind::Length, "mm") => number,
        (Kind::Length, "cm") => number * 10.0,
        (Kind::Length, "m") => number * 1000.0,
        (Kind::Percent, "percent") => number,
        (Kind::Angle, "degree_(angle)") => number,
        _ => return None,
    };
    Some(value)
}

/// Reads a quantity object. For a range, which has `minValue` and
/// `maxValue`, the model takes the larger end. A `null`, a value that is
/// not a JSON number, or a unit outside the kind gives nothing.
pub fn quantity(value: &Value, kind: Kind) -> Option<f64> {
    let object = value.as_object()?;
    let unit_code = object.get("unitCode")?.as_str()?;
    let number = match object.get("maxValue") {
        Some(max) => max,
        None => object.get("value")?,
    };
    // `as_f64` gives a number only for a JSON number: "5" is refused.
    convert(unit_code, number.as_f64()?, kind)
}

/// Reads the temperature of a forecast period, as a quantity or in the
/// plain form: a bare number with `temperatureUnit` `F` or `C`.
pub fn period_temperature(period: &Value) -> Option<f64> {
    match period.get("temperature")? {
        Value::Number(number) => {
            let number = number.as_f64()?;
            match period.get("temperatureUnit")?.as_str()? {
                "F" => Some(units::f_to_c(number)),
                "C" => Some(number),
                _ => None,
            }
        }
        other => quantity(other, Kind::Temperature),
    }
}

/// Reads a wind speed of a forecast period, `windSpeed` or `windGust`, as
/// a quantity or as plain text.
pub fn period_speed(period: &Value, key: &str) -> Option<f64> {
    match period.get(key)? {
        Value::String(text) => speed_text(text),
        other => quantity(other, Kind::Speed),
    }
}

/// Reads a speed text such as `5 mph` or `5 to 10 mph`: the largest number
/// in it, in the unit of its last word (`mph`, `km/h` or `kt`). For a range
/// that is the upper end, as for a range quantity, so that both forms give
/// the same model.
pub fn speed_text(text: &str) -> Option<f64> {
    let largest = numbers_in(text).into_iter().reduce(f64::max)?;
    match text.split_whitespace().last()? {
        "mph" => Some(units::mph_to_kmh(largest)),
        "km/h" => Some(largest),
        "kt" => Some(units::kn_to_kmh(largest)),
        _ => None,
    }
}

/// The decimal numbers written in a text, such as 5 and 10 in `5 to 10 mph`.
fn numbers_in(text: &str) -> Vec<f64> {
    let mut numbers = Vec::new();
    let mut current = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() || (c == '.' && !current.is_empty() && !current.contains('.')) {
            current.push(c);
        } else if !current.is_empty() {
            if let Ok(n) = current.trim_end_matches('.').parse() {
                numbers.push(n);
            }
            current.clear();
        }
    }
    numbers
}

/// The 16 compass points, from north clockwise, each 22.5° after the last.
const COMPASS: [&str; 16] = [
    "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW",
    "NNW",
];

/// The degrees of a compass point, such as 22.5 for `NNE`. Any other text,
/// a lower-case one included, gives nothing.
pub fn compass(text: &str) -> Option<f64> {
    let index = COMPASS.iter().position(|point| *point == text)?;
    Some(index as f64 * 22.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{read_tsv, recorded};

    fn kind_named(name: &str) -> Kind {
        match name {
            "temperature" => Kind::Temperature,
            "speed" => Kind::Speed,
            "length" => Kind::Length,
            "percent" => Kind::Percent,
            "angle" => Kind::Angle,
            _ => panic!("unknown kind {name}"),
        }
    }

    // Each row of the expected quantity table gives its model value: every
    // unit in every namespace and with none, and an unknown unit, a unit of
    // another quantity and a value that is not a number give nothing. A
    // value that is a JSON object holds the quantity's own keys, such as
    // the two ends of a range, beside its unit; a plain value is the
    // quantity's `value`.
    #[test]
    fn each_unit_code_namespace_and_value_gives_its_model_value() {
        let rows = read_tsv("expected/quantities.tsv");
        assert!(rows.len() >= 25);
        for row in rows {
            let value: Value = serde_json::from_str(&row["value"]).unwrap();
            let object = match value {
                Value::Object(mut keys) => {
                    keys.insert("unitCode".into(), row["unit_code"].clone().into());
                    Value::Object(keys)
                }
                value => serde_json::json!({"unitCode": row["unit_code"], "value": value}),
            };
            let got = quantity(&object, kind_named(&row["kind"]));
            let expected: Option<f64> = match row["model"].as_str() {
                "null" => None,
                text => Some(text.parse().unwrap()),
            };
            let context = format!("{} {} {}", row["unit_code"], row["value"], row["kind"]);
            match (got, expected) {
                (Some(got), Some(expected)) => {
                    assert!(crate::testing::close(got, expected), "{context}: {got}")
                }
                (got, expected) => assert_eq!(got, expected, "{context}"),
            }
        }
    }

    // A range takes its upper end, in both the quantity and the text form,
    // and a speed text in another unit or with no number gives nothing.
    #[test]
    fn a_range_takes_its_upper_end_in_both_forms() {
        let range =
            serde_json::json!({"unitCode": "wmoUnit:km_h-1", "minValue": 1.852, "maxValue": 7.408});
        assert_eq!(quantity(&range, Kind::Speed), Some(7.408));
        assert_eq!(speed_text("5 to 10 mph"), Some(units::mph_to_kmh(10.0)));
        assert_eq!(speed_text("10 to 5 mph"), Some(units::mph_to_kmh(10.0)));
        assert_eq!(speed_text("6 mph"), Some(units::mph_to_kmh(6.0)));
        assert_eq!(speed_text("15 km/h"), Some(15.0));
        assert_eq!(speed_text("4 kt"), Some(units::kn_to_kmh(4.0)));
        assert_eq!(speed_text("2.5 mph"), Some(units::mph_to_kmh(2.5)));
        for text in ["mph", "calm", "5 m/s", "5 to 10", ""] {
            assert_eq!(speed_text(text), None, "{text}");
        }
    }

    // The plain temperature reads in its own unit letter; another letter
    // gives nothing.
    #[test]
    fn a_plain_temperature_reads_in_its_unit() {
        let f = serde_json::json!({"temperature": 42, "temperatureUnit": "F"});
        let c = serde_json::json!({"temperature": 5, "temperatureUnit": "C"});
        let k = serde_json::json!({"temperature": 280, "temperatureUnit": "K"});
        assert_eq!(period_temperature(&f), Some(units::f_to_c(42.0)));
        assert_eq!(period_temperature(&c), Some(5.0));
        assert_eq!(period_temperature(&k), None);
    }

    // Each of the 16 compass points gives its degrees, and every direction
    // in the Denver forecasts is one of them; other texts give nothing.
    #[test]
    fn each_compass_point_gives_its_degrees() {
        let expected = [
            ("N", 0.0),
            ("NNE", 22.5),
            ("NE", 45.0),
            ("ENE", 67.5),
            ("E", 90.0),
            ("ESE", 112.5),
            ("SE", 135.0),
            ("SSE", 157.5),
            ("S", 180.0),
            ("SSW", 202.5),
            ("SW", 225.0),
            ("WSW", 247.5),
            ("W", 270.0),
            ("WNW", 292.5),
            ("NW", 315.0),
            ("NNW", 337.5),
        ];
        for (point, degrees) in expected {
            assert_eq!(compass(point), Some(degrees), "{point}");
        }
        for text in ["", "n", "North", "NNNE", "N ", "VRB"] {
            assert_eq!(compass(text), None, "{text}");
        }
        for file in ["nws/denver/forecast", "nws/denver/hourly"] {
            let body: Value = serde_json::from_slice(&recorded(file).body).unwrap();
            for period in body["properties"]["periods"].as_array().unwrap() {
                let text = period["windDirection"].as_str().unwrap();
                assert!(compass(text).is_some(), "{file}: {text}");
            }
        }
    }
}
