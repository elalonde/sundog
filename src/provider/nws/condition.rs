//! The condition of an NWS forecast period or observation.
//!
//! NWS gives two hints: an icon link, whose path holds a weather code and
//! whether it is day or night, and a short English text. The code is the
//! more exact of the two, so it decides in most cases. The text decides for
//! a link of another form or a code this table does not know, and where it
//! names a mix such as rain and snow while the code names only one of them.

use crate::provider::Condition;

/// The start of an icon link of the form the codes below apply to.
const ICON_PREFIX: &str = "https://api.weather.gov/icons/land/";

/// The condition of each NWS icon code; each code has its own. A code that
/// is not here is `Unknown`.
///
/// The sky codes name the share of the sky that cloud covers, in eighths:
/// `few` is one to three (mostly clear), `sct` three to five (partly
/// cloudy), `bkn` five to seven (mostly cloudy) and `ovc` all of it. The
/// NWS icon list calls the `_hi` codes low cloud cover, so they take the
/// mostly clear forms, and `tsra_sct` medium cover, the partly cloudy one.
fn code_condition(code: &str) -> Condition {
    match code {
        "skc" => Condition::Clear,
        "few" => Condition::MostlyClear,
        "sct" => Condition::PartlyCloudy,
        "bkn" => Condition::MostlyCloudy,
        "ovc" => Condition::Cloudy,
        "wind_skc" => Condition::WindyClear,
        "wind_few" => Condition::WindyMostlyClear,
        "wind_sct" => Condition::WindyPartlyCloudy,
        "wind_bkn" => Condition::WindyMostlyCloudy,
        "wind_ovc" => Condition::WindyCloudy,
        "snow" => Condition::Snow,
        "rain_snow" => Condition::RainSnow,
        "rain_sleet" => Condition::RainSleet,
        "snow_sleet" => Condition::SnowSleet,
        "fzra" => Condition::FreezingRain,
        "rain_fzra" => Condition::RainFreezingRain,
        "snow_fzra" => Condition::SnowFreezingRain,
        "sleet" => Condition::Sleet,
        "rain" => Condition::Rain,
        "rain_showers" => Condition::Showers,
        "rain_showers_hi" => Condition::ShowersMostlyClear,
        "tsra" => Condition::Thunderstorm,
        "tsra_sct" => Condition::ThunderstormPartlyCloudy,
        "tsra_hi" => Condition::ThunderstormMostlyClear,
        "tornado" => Condition::Tornado,
        "hurricane" => Condition::Hurricane,
        "tropical_storm" => Condition::TropicalStorm,
        "dust" => Condition::Dust,
        "smoke" => Condition::Smoke,
        "haze" => Condition::Haze,
        "hot" => Condition::Hot,
        "cold" => Condition::Cold,
        "blizzard" => Condition::Blizzard,
        "fog" => Condition::Fog,
        _ => Condition::Unknown,
    }
}

/// Reads an icon link such as
/// `https://api.weather.gov/icons/land/night/snow,20/snow,30?size=medium`:
/// day or night, and the condition of its first code (`snow`). A link of
/// another form gives nothing.
pub fn from_icon(link: &str) -> Option<(Condition, bool)> {
    let rest = link.strip_prefix(ICON_PREFIX)?;
    let (is_day, rest) = if let Some(rest) = rest.strip_prefix("day/") {
        (true, rest)
    } else {
        (false, rest.strip_prefix("night/")?)
    };
    let code = rest.split(['/', ',', '?']).next().unwrap_or("");
    Some((code_condition(code), is_day))
}

/// A forecast or observation text, lower-cased, with each `/` read as
/// ` and `, since NWS writes both "Rain And Snow" and "Rain/Snow".
struct Words(String);

impl Words {
    fn new(text: &str) -> Words {
        Words(text.to_lowercase().replace('/', " and "))
    }

    /// Whether any of `parts` occurs anywhere in the text, inside a longer
    /// word too.
    fn has(&self, parts: &[&str]) -> bool {
        parts.iter().any(|part| self.0.contains(part))
    }

    /// Whether `word` occurs with no letter right before or after it, so
    /// that `hot` is not found in "shot" or `cold` in "colder".
    fn has_word(&self, word: &str) -> bool {
        let text = self.0.as_bytes();
        self.0.match_indices(word).any(|(at, _)| {
            let before = at.checked_sub(1).map(|i| text[i]);
            let after = text.get(at + word.len()).copied();
            !before.is_some_and(|b| b.is_ascii_lowercase())
                && !after.is_some_and(|b| b.is_ascii_lowercase())
        })
    }

    /// Whether the text names rain once its freezing rain is taken out, so
    /// that "Freezing Rain" alone is not also plain rain.
    fn has_rain_besides_freezing_rain(&self) -> bool {
        let rest = self
            .0
            .replace("freezing rain", "")
            .replace("freezing drizzle", "");
        Words(rest).has(&["rain", "drizzle"])
    }
}

/// The chance words that stand for a mostly clear sky between the showers
/// or storms: NWS pairs isolated with a 10 % chance, and slight chance and
/// widely scattered with 20 %.
const FEW_CHANCE: [&str; 3] = ["isolated", "slight chance", "widely scattered"];

/// The condition of a forecast text such as `Slight Chance Snow Showers`,
/// or of an observation's text such as `Light Ice Pellets`. The first rule
/// that holds wins, so the order below decides a text that names two kinds
/// of weather: the one that matters most to the reader, or the one whose
/// words hold the other's, comes first.
pub fn from_text(text: &str) -> Condition {
    let w = Words::new(text);

    // The named storms come before thunder, since a tropical forecast often
    // names thunderstorms too and the storm is what the reader must see.
    // An observation names a funnel cloud with that phrase.
    if w.has(&["tornado", "funnel cloud"]) {
        return Condition::Tornado;
    }
    if w.has(&["hurricane"]) {
        return Condition::Hurricane;
    }
    if w.has(&["tropical storm"]) {
        return Condition::TropicalStorm;
    }

    // The chance words stand in for the cloud cover, which the text does
    // not give: a chance of 30 to 50 % (scattered, chance) is a partly
    // cloudy sky between the storms.
    if w.has(&["thunder", "t-storm"]) {
        return if w.has(&FEW_CHANCE) {
            Condition::ThunderstormMostlyClear
        } else if w.has(&["scattered", "chance"]) {
            Condition::ThunderstormPartlyCloudy
        } else {
            Condition::Thunderstorm
        };
    }

    // Graupel comes after the storms, so that a storm with small hail stays
    // a storm, and before snow and rain, since `snow pellets` holds `snow`.
    if w.has(&["graupel", "snow pellets", "small hail"]) {
        return Condition::Graupel;
    }
    if w.has(&["blizzard"]) {
        return Condition::Blizzard;
    }

    // Freezing rain before sleet and rain, because its words hold "rain".
    // Freezing fog is fog, which the air rule below gives.
    if w.has(&["freezing rain", "freezing drizzle"]) {
        return if w.has(&["snow"]) {
            Condition::SnowFreezingRain
        } else if w.has_rain_besides_freezing_rain() {
            Condition::RainFreezingRain
        } else {
            Condition::FreezingRain
        };
    }

    // Sleet is ice pellets. NWS's glossary has no entry for a wintry mix;
    // snow with sleet is the nearest of its codes.
    if w.has(&["sleet", "ice pellets"]) {
        return if w.has(&["snow"]) {
            Condition::SnowSleet
        } else if w.has(&["rain", "drizzle"]) {
            Condition::RainSleet
        } else {
            Condition::Sleet
        };
    }
    if w.has(&["wintry mix"]) {
        return Condition::SnowSleet;
    }

    // Any text with both snow and rain shows both, in whichever order or
    // form it names them, such as "Rain Showers And Snow Showers".
    if w.has(&["snow"]) && w.has(&["rain", "drizzle"]) {
        return Condition::RainSnow;
    }
    // Blowing snow too, which NWS draws with its snow icon.
    if w.has(&["snow", "flurries"]) {
        return Condition::Snow;
    }
    if w.has(&["showers"]) {
        return if w.has(&FEW_CHANCE) {
            Condition::ShowersMostlyClear
        } else {
            Condition::Showers
        };
    }
    if w.has(&["rain", "drizzle"]) {
        return Condition::Rain;
    }

    // The air, fog first, as it limits sight the most. NWS draws blowing
    // sand with its dust icon.
    if w.has(&["fog", "mist"]) {
        return Condition::Fog;
    }
    if w.has(&["smoke"]) {
        return Condition::Smoke;
    }
    if w.has(&["dust"]) || w.has_word("sand") {
        return Condition::Dust;
    }
    if w.has(&["haze"]) {
        return Condition::Haze;
    }

    if w.has_word("hot") {
        return Condition::Hot;
    }
    if w.has_word("cold") {
        return Condition::Cold;
    }

    // NWS counts breezy, brisk and blustery as 15 to 25 mph, below windy
    // at 20 to 30 mph, so only `windy` makes a windy sky.
    let windy = w.has(&["windy"]);
    let sky = if w.has(&["mostly cloudy"]) {
        Some((Condition::MostlyCloudy, Condition::WindyMostlyCloudy))
    } else if w.has(&["partly"]) {
        Some((Condition::PartlyCloudy, Condition::WindyPartlyCloudy))
    } else if w.has(&["mostly sunny", "mostly clear", "few clouds"]) {
        Some((Condition::MostlyClear, Condition::WindyMostlyClear))
    } else if w.has(&["cloudy", "overcast"]) {
        Some((Condition::Cloudy, Condition::WindyCloudy))
    } else if w.has(&["sunny", "clear", "fair"]) {
        Some((Condition::Clear, Condition::WindyClear))
    } else {
        None
    };
    match sky {
        Some((calm, _)) if !windy => calm,
        Some((_, with_wind)) => with_wind,
        None if windy => Condition::WindyClear,
        None => Condition::Unknown,
    }
}

/// The condition from an icon link and a text, either of which may be
/// missing: the link's when it gives a known code, else the text's, except
/// that a code for one kind of precipitation gives way to a text that names
/// a mix. Day or night comes from the link alone, when it has the form to
/// say.
///
/// The exception is there because NWS sends the code of snow for a text
/// such as "Chance Rain And Snow", so the code alone would hide the rain.
/// Sleet and freezing rain give way only to a mix that still names them:
/// ice is the part of the weather that a reader must not lose, and "Rain
/// And Snow" would hide it. Every other code stays, whatever the text says.
/// A storm matters more than the kind of precipitation. A sky code stands
/// for a dry first part of the period, as in "Mostly Sunny then Chance Rain
/// And Snow Showers", and the mix must not be shown before it is due.
///
/// By day NWS's codes stand one step cloudier than its words for the same
/// period: `few` comes with "Sunny", `sct` with "Mostly Sunny". Each is
/// read by its own meaning, so a day period without its link shows one step
/// clearer than the same period with it. NWS marks the link as deprecated;
/// it is read while NWS still sends it.
pub fn condition(icon: Option<&str>, text: Option<&str>) -> (Condition, Option<bool>) {
    let of_text = text.map_or(Condition::Unknown, from_text);
    let Some((of_link, is_day)) = icon.and_then(from_icon) else {
        return (of_text, None);
    };
    // Each code has a condition of its own, so the condition of the link
    // stands for its code here.
    let text_wins = match of_link {
        Condition::Unknown => true,
        Condition::Snow | Condition::Rain | Condition::Showers | Condition::ShowersMostlyClear => {
            matches!(
                of_text,
                Condition::RainSnow
                    | Condition::RainSleet
                    | Condition::SnowSleet
                    | Condition::RainFreezingRain
                    | Condition::SnowFreezingRain
            )
        }
        Condition::Sleet => matches!(of_text, Condition::RainSleet | Condition::SnowSleet),
        Condition::FreezingRain => matches!(
            of_text,
            Condition::RainFreezingRain | Condition::SnowFreezingRain
        ),
        _ => false,
    };
    (if text_wins { of_text } else { of_link }, Some(is_day))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::v02::{read_tsv, recorded};
    use crate::testing::{CODE_ONLY_CONDITIONS, CONDITIONS, TWELVE_CONDITIONS};
    use serde_json::Value;
    use std::collections::BTreeSet;

    // `sand`, `hot` and `cold` count as words at the start and the end of
    // a text and beside a space or a sign, and not with a letter right
    // before or after them. So a text that holds "sand" only inside a
    // longer word shows what the rest of it says, not dust, and "Shot" and
    // "Colder" are neither hot nor cold.
    #[test]
    fn sand_hot_and_cold_count_only_as_whole_words() {
        for word in ["sand", "hot", "cold"] {
            for (text, whole) in [
                (word.to_owned(), true),
                (format!("{word} later"), true),
                (format!("very {word}"), true),
                (format!("{word}/rain"), true),
                (format!("({word})"), true),
                (format!("x{word}"), false),
                (format!("{word}y"), false),
                (format!("the{word}s"), false),
            ] {
                assert_eq!(Words::new(&text).has_word(word), whole, "{text}");
            }
        }
        assert_eq!(from_text("Blowing Sand"), Condition::Dust);
        assert_eq!(
            from_text("Mostly Sunny Near Thousand Oaks"),
            from_text("Mostly Sunny")
        );
        assert_eq!(from_text("Hot"), Condition::Hot);
        assert_eq!(from_text("Sunny And Shot"), from_text("Sunny"));
        assert_eq!(from_text("Cold"), Condition::Cold);
        assert_eq!(from_text("Sunny And Colder"), from_text("Sunny"));
    }

    /// The codes of the NWS icon list, all 34 of them.
    fn icon_codes() -> Vec<String> {
        let icons: Value = serde_json::from_slice(&recorded("nws/docs/icons").body).unwrap();
        let codes: Vec<String> = icons["icons"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(codes.len(), 34);
        codes
    }

    /// The first weather code of an icon link of the form the codes apply
    /// to, or nothing for a link of another form.
    fn first_code(link: &str) -> Option<String> {
        let (_, codes) = link.strip_prefix(ICON_PREFIX)?.split_once('/')?;
        Some(codes.split(['/', ',', '?']).next()?.to_owned())
    }

    // The icon links of the form the codes apply to are on the server that
    // every request goes to. If that server changed alone, every icon link
    // would count as one of another form, and the conditions would come
    // from the texts with no error shown.
    #[test]
    fn the_icon_links_of_the_codes_are_on_the_server_of_the_requests() {
        assert_eq!(
            ICON_PREFIX,
            format!("{}/icons/land/", super::super::request::ORIGIN)
        );
    }

    // Each link and text of the expected condition table gives its
    // condition, and a link gives its day or night; a link of another form
    // gives nothing. The table holds every code of the NWS icon list by day
    // and by night, and texts that hold each text rule and its order: the
    // named storms before thunder, the chance words of the storms and the
    // showers, graupel, freezing rain before sleet, the mixes, the air in
    // its own order, heat and cold only as whole words, and the wind words
    // that are not windy.
    #[test]
    fn each_link_and_text_gives_its_condition_and_day() {
        let rows = read_tsv("expected/conditions.tsv");
        assert!(rows.len() >= 200);
        let graupel = rows.iter().filter(|r| r["condition"] == "graupel").count();
        assert!(graupel >= 3, "{graupel} graupel rows");

        let codes = icon_codes();
        let linked: BTreeSet<(String, bool)> = rows
            .iter()
            .filter(|r| r["input"] == "icon")
            .filter_map(|r| {
                let (_, is_day) = from_icon(&r["value"])?;
                Some((first_code(&r["value"])?, is_day))
            })
            .collect();
        for code in &codes {
            for is_day in [true, false] {
                assert!(linked.contains(&(code.clone(), is_day)), "{code} {is_day}");
            }
        }
        let texts: BTreeSet<&str> = rows
            .iter()
            .filter(|r| r["input"] == "text")
            .map(|r| r["value"].as_str())
            .collect();
        for text in [
            "Tropical Storm With Thunderstorms",
            "Widely Scattered Thunderstorms",
            "Scattered Showers And Isolated Thunderstorms",
            "Freezing Rain And Sleet",
            "Freezing Fog",
            "Snow/Sleet",
            "Wintry Mix",
            "Chance Rain And Snow Pellets",
            "Overcast And Blustery",
            "Colder",
            "Shot",
            "Smoke And Fog",
            "Ice Pellets",
            "Funnel Cloud",
        ] {
            assert!(texts.contains(text), "{text}");
        }

        for row in rows {
            let value = &row["value"];
            match row["input"].as_str() {
                "icon" => {
                    let got = from_icon(value);
                    if row["condition"] == "none" {
                        assert_eq!(got, None, "{value}");
                    } else {
                        let (condition, is_day) = got.unwrap_or_else(|| panic!("{value}"));
                        assert_eq!(condition.name(), row["condition"], "{value}");
                        assert_eq!(is_day.to_string(), row["is_day"], "{value}");
                    }
                }
                "text" => assert_eq!(from_text(value).name(), row["condition"], "{value:?}"),
                other => panic!("unknown input {other}"),
            }
        }
    }

    // Each pair of a link and a text gives the condition of its row, and
    // day or night as the link alone says. An empty cell is a link or a
    // text that is absent. The table holds each of the 34 codes of the NWS
    // icon list with a text that names rain and snow. It also holds each of
    // the six codes for one kind of precipitation with all five mixes, so
    // that a code that gives way to too many or too few of them shows, and
    // a period whose first part is dry. These are checked first, because a
    // table without them would pass and prove little.
    #[test]
    fn a_link_and_a_text_together_give_their_condition() {
        let rows = read_tsv("expected/condition-pairs.tsv");
        assert_eq!(rows.len(), 108);
        let pairs: BTreeSet<(String, &str)> = rows
            .iter()
            .filter_map(|r| Some((first_code(&r["link"])?, from_text(&r["text"]).name())))
            .collect();
        for code in icon_codes() {
            assert!(pairs.contains(&(code.clone(), "rain_snow")), "{code}");
        }
        for code in [
            "rain",
            "rain_showers",
            "rain_showers_hi",
            "snow",
            "sleet",
            "fzra",
        ] {
            for mix in [
                "rain_snow",
                "rain_sleet",
                "snow_sleet",
                "rain_freezing_rain",
                "snow_freezing_rain",
            ] {
                assert!(pairs.contains(&(code.to_owned(), mix)), "{code} {mix}");
            }
        }
        assert!(rows.iter().any(|r| {
            r["link"].contains("/day/sct/snow,30?")
                && r["text"] == "Mostly Sunny then Chance Rain And Snow Showers"
                && r["condition"] == "partly_cloudy"
        }));

        for row in &rows {
            let cell = |name: &str| Some(row[name].as_str()).filter(|value| !value.is_empty());
            let (link, text) = (cell("link"), cell("text"));
            let (got, is_day) = condition(link, text);
            assert_eq!(got.name(), row["condition"], "{link:?} {text:?}");
            let link_is_day = link.and_then(|link| {
                let rest = link.strip_prefix(ICON_PREFIX)?;
                Some(rest.starts_with("day/"))
            });
            assert_eq!(is_day, link_is_day, "{link:?} {text:?}");
        }
    }

    // Every code of the NWS icon list, by day and by night, every link and
    // text of the recorded forecasts and observations, and every row of the
    // condition table, and the condition that each recorded observation
    // gives by itself, present weather included, give one of the 41
    // conditions. Graupel is among those given, and each condition beyond
    // the earlier twelve occurs in the condition table, except the four
    // that only the WMO weather codes give, which never occur there. Each
    // code of the list gives a condition of its own.
    #[test]
    fn every_condition_the_provider_gives_is_one_of_the_set() {
        let mut given = Vec::new();
        let codes = icon_codes();
        let own: BTreeSet<&str> = codes
            .iter()
            .map(|code| code_condition(code).name())
            .collect();
        assert_eq!(own.len(), codes.len(), "two codes share a condition");
        assert!(!own.contains("unknown"));
        for code in &codes {
            for time in ["day", "night"] {
                let link = format!("{ICON_PREFIX}{time}/{code}?size=medium");
                given.push((link.clone(), condition(Some(&link), None).0));
            }
        }
        for file in [
            "nws/denver/forecast",
            "nws/denver/forecast-legacy",
            "nws/denver/hourly",
            "nws/leadville/forecast",
            "nws/leadville/hourly",
        ] {
            let body: Value = serde_json::from_slice(&recorded(file).body).unwrap();
            for period in body["properties"]["periods"].as_array().unwrap() {
                let icon = period["icon"].as_str();
                let text = period["shortForecast"].as_str();
                given.push((format!("{file} {icon:?}"), condition(icon, text).0));
            }
        }
        for row in read_tsv("expected/conditions.tsv") {
            let value = row["value"].as_str();
            let got = match row["input"].as_str() {
                "icon" => condition(Some(value), None).0,
                _ => condition(None, Some(value)).0,
            };
            given.push((value.to_owned(), got));
        }
        for row in read_tsv("expected/weather/observations.tsv") {
            let file = format!("nws/{}", row["file"]);
            let body = recorded(&file).body;
            if let Some(own) = super::super::model::observation_condition(&body) {
                given.push((file, own));
            }
        }
        assert!(given.iter().any(|(_, c)| *c == Condition::Graupel));
        for (input, condition) in &given {
            let json = serde_json::to_value(condition).unwrap();
            let name = json.as_str().unwrap();
            assert!(CONDITIONS.contains(&name), "{input}: {name}");
        }
        let in_table: BTreeSet<String> = read_tsv("expected/conditions.tsv")
            .into_iter()
            .map(|row| row["condition"].clone())
            .collect();
        for name in CODE_ONLY_CONDITIONS {
            assert!(!in_table.contains(name), "{name} is in the condition table");
        }
        let new: Vec<&str> = CONDITIONS
            .into_iter()
            .filter(|name| {
                !TWELVE_CONDITIONS.contains(name) && !CODE_ONLY_CONDITIONS.contains(name)
            })
            .collect();
        assert_eq!(new.len(), 25);
        for name in new {
            assert!(
                in_table.contains(name),
                "{name} is not in the condition table"
            );
        }
    }

    // A link with a code that is not known falls back to the text, and the
    // link still says that it is night. A marine link, of another form,
    // falls back to the text too and says nothing of the day. With neither
    // a link nor a text the condition is unknown. A known code decides over
    // a text that names other weather, and the link gives its day.
    #[test]
    fn an_unknown_or_foreign_link_falls_back_to_the_text() {
        let unknown = "https://api.weather.gov/icons/land/night/unheard_of?size=small";
        assert_eq!(
            condition(Some(unknown), Some("Light Snow")),
            (Condition::Snow, Some(false))
        );
        let marine = "https://api.weather.gov/icons/marine/day/skc";
        assert_eq!(
            condition(Some(marine), Some("Rain")),
            (Condition::Rain, None)
        );
        assert_eq!(condition(None, None), (Condition::Unknown, None));
        let known = "https://api.weather.gov/icons/land/day/skc";
        assert_eq!(
            condition(Some(known), Some("Rain")),
            (Condition::Clear, Some(true))
        );
    }
}
