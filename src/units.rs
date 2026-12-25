//! Unit conversions and the texts that the view shows for a temperature, a
//! wind speed, a snow amount and a rain amount.
//!
//! The forecast model always holds metric values (°C, km/h, mm). Only the
//! view converts them, to the units that the user picked, so that changing
//! the setting never changes the model or the cache. Each conversion is
//! written with one fixed order of operations, so that its result is the
//! same to the last bit on every machine and matches the expected files.
//!
//! The number of each text is written here, with no grouping and the point
//! as its decimal mark, and the message of the language in use only adds
//! the unit to it; every language keeps the English unit, so `28°F` reads
//! the same in each of them.

use crate::i18n::fl;

/// The units that the user sees: Celsius goes with km/h and cm, Fahrenheit
/// with mph and inches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Unit {
    Celsius,
    Fahrenheit,
}

/// The kilometres in one mile, exactly, by the international definition.
const KM_PER_MILE: f64 = 1.609344;

pub fn f_to_c(f: f64) -> f64 {
    (f - 32.0) * 5.0 / 9.0
}

pub fn c_to_f(c: f64) -> f64 {
    c * 9.0 / 5.0 + 32.0
}

pub fn mph_to_kmh(v: f64) -> f64 {
    v * KM_PER_MILE
}

pub fn kmh_to_mph(v: f64) -> f64 {
    v / KM_PER_MILE
}

/// Metres per second to km/h: 3600 s per hour over 1000 m per km.
pub fn ms_to_kmh(v: f64) -> f64 {
    v * 3.6
}

/// Knots to km/h: one nautical mile is exactly 1.852 km.
pub fn kn_to_kmh(v: f64) -> f64 {
    v * 1.852
}

pub fn mm_to_in(v: f64) -> f64 {
    v / 25.4
}

/// Millimetres to centimetres. Dividing by 10 rather than multiplying by 0.1
/// matters: 0.1 has no exact binary form, so the product would differ in the
/// last bit for some values.
pub fn mm_to_cm(v: f64) -> f64 {
    v / 10.0
}

/// Rounds to a whole number, half away from zero, and writes it with no sign
/// for zero, so that -0.4 shows as `0` and never as `-0`.
pub fn whole(value: f64) -> String {
    let n = value.round() as i64;
    n.to_string()
}

/// Rounds to one decimal, half away from zero on the value times ten, and
/// writes it with no sign for zero (`0.0`, never `-0.0`).
fn one_decimal(value: f64) -> String {
    let tenths = (value * 10.0).round() as i64;
    let sign = if tenths < 0 { "-" } else { "" };
    let magnitude = tenths.unsigned_abs();
    format!("{sign}{}.{}", magnitude / 10, magnitude % 10)
}

/// The text of a temperature of the model, in °C, in the user's unit:
/// `-2°C` or `28°F`.
pub fn temperature_text(celsius: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => fl!("unit-temp-c", n = whole(celsius)),
        Unit::Fahrenheit => fl!("unit-temp-f", n = whole(c_to_f(celsius))),
    }
}

/// The text of a wind speed of the model, in km/h, in the user's unit:
/// `11 km/h` or `7 mph`.
pub fn wind_text(kmh: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => fl!("unit-speed-kmh", n = whole(kmh)),
        Unit::Fahrenheit => fl!("unit-speed-mph", n = whole(kmh_to_mph(kmh))),
    }
}

/// The text of a snow amount of the model, in mm, in the user's unit:
/// `1.4 cm` or `0.6 in`.
pub fn snow_text(mm: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => fl!("unit-length-cm", n = one_decimal(mm_to_cm(mm))),
        Unit::Fahrenheit => fl!("unit-length-in", n = one_decimal(mm_to_in(mm))),
    }
}

/// Rounds to two decimals, half away from zero on the value times a
/// hundred, and writes it with no sign for zero (`0.00`, never `-0.00`).
fn two_decimals(value: f64) -> String {
    let hundredths = (value * 100.0).round() as i64;
    let sign = if hundredths < 0 { "-" } else { "" };
    let magnitude = hundredths.unsigned_abs();
    format!("{sign}{}.{:02}", magnitude / 100, magnitude % 100)
}

/// The text of a liquid amount of the model, such as the rain of one hour,
/// in mm, in the user's unit: `0.02 in` or `0.5 mm`. Inches take two
/// decimals because the rain of one hour is mostly under a tenth of an
/// inch, which one decimal would show as no rain at all. With Celsius the
/// amount stays in millimetres, the unit in which forecasts give rain,
/// unlike snow, which is given in centimetres.
pub fn liquid_text(mm: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => fl!("unit-length-mm", n = one_decimal(mm)),
        Unit::Fahrenheit => fl!("unit-length-in", n = two_decimals(mm_to_in(mm))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{read_tsv, repr_f64};

    fn conversion(name: &str) -> Option<fn(f64) -> f64> {
        Some(match name {
            "f_to_c" => f_to_c,
            "c_to_f" => c_to_f,
            "mph_to_kmh" => mph_to_kmh,
            "kmh_to_mph" => kmh_to_mph,
            "ms_to_kmh" => ms_to_kmh,
            "kn_to_kmh" => kn_to_kmh,
            "mm_to_in" => mm_to_in,
            "mm_to_cm" => mm_to_cm,
            _ => return None,
        })
    }

    fn view_text(name: &str) -> Option<fn(f64) -> String> {
        Some(match name {
            "panel_celsius" => |v| temperature_text(v, Unit::Celsius),
            "panel_fahrenheit" => |v| temperature_text(v, Unit::Fahrenheit),
            "wind_celsius" => |v| wind_text(v, Unit::Celsius),
            "wind_fahrenheit" => |v| wind_text(v, Unit::Fahrenheit),
            "snow_celsius" => |v| snow_text(v, Unit::Celsius),
            "snow_fahrenheit" => |v| snow_text(v, Unit::Fahrenheit),
            _ => return None,
        })
    }

    // Every conversion row of the expected unit table gives its output to
    // the last bit, and each of the eight conversions has rows.
    #[test]
    fn each_conversion_equals_the_expected_value_bit_for_bit() {
        let mut seen = std::collections::BTreeSet::new();
        for row in read_tsv("expected/units.tsv") {
            let Some(convert) = conversion(&row["conversion"]) else {
                continue;
            };
            seen.insert(row["conversion"].clone());
            let input: f64 = row["input"].parse().unwrap();
            let expected: f64 = row["output"].parse().unwrap();
            let got = convert(input);
            assert_eq!(
                got.to_bits(),
                expected.to_bits(),
                "{} of {}: got {}, expected {}",
                row["conversion"],
                row["input"],
                repr_f64(got),
                row["output"]
            );
        }
        assert_eq!(seen.len(), 8, "{seen:?}");
    }

    // Every view-text row of the expected unit table, for temperature, wind
    // and snow in both units, gives exactly its text, and every row of the
    // table is either a conversion or a view text.
    #[test]
    fn each_view_text_is_the_expected_text_in_both_units() {
        crate::i18n::testing::english();
        let mut seen = std::collections::BTreeSet::new();
        for row in read_tsv("expected/units.tsv") {
            let name = &row["conversion"];
            if conversion(name).is_some() {
                continue;
            }
            let text = view_text(name).unwrap_or_else(|| panic!("unknown row {name}"));
            seen.insert(name.clone());
            let input: f64 = row["input"].parse().unwrap();
            assert_eq!(text(input), row["output"], "{name} of {}", row["input"]);
        }
        assert_eq!(seen.len(), 6, "{seen:?}");
    }
}
