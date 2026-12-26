//! The place search: a text such as `Leadville, CO` in, a list of named
//! places with their coordinates out.
//!
//! The search goes through the `Geocoder` interface, so that the settings
//! page never depends on the service behind it: it sees the results, the
//! errors and the attribution text that the service asks to be shown. Apart
//! from this folder, only the forecast provider of the same service and the
//! file of the provider layer that makes it name the service. A geocoder is
//! not a weather provider and keeps no cache; each search is one request.

use std::sync::Arc;

use serde::Serialize;

use crate::http::RealTransport;
use crate::i18n::fl;
use crate::provider::Place;

mod open_meteo;

/// The most results that one search lists.
pub const MAX_RESULTS: usize = 10;

/// The message shown while a search runs.
pub const SEARCHING: &str = "Searching…";

/// One place that a search found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GeoResult {
    /// The service's number for the place, when it gave one.
    pub id: Option<i64>,
    pub name: String,
    /// The coordinates as the service sent them, with all their decimals.
    pub latitude: f64,
    pub longitude: f64,
    /// The state or region.
    pub admin1: Option<String>,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub timezone: Option<String>,
    /// The text that names the result in the list and, once chosen, in the
    /// popup's header.
    pub label: String,
    /// The coordinates rounded to 2 decimals, as every request sends them.
    pub place: String,
}

impl GeoResult {
    /// A result from the fields of an answer, with its label and its place
    /// text worked out from them. A field given as `None` was absent or
    /// blank in the answer.
    pub fn new(
        id: Option<i64>,
        name: String,
        (latitude, longitude): (f64, f64),
        admin1: Option<String>,
        country: Option<String>,
        country_code: Option<String>,
        timezone: Option<String>,
    ) -> GeoResult {
        GeoResult {
            label: label(&name, admin1.as_deref(), country.as_deref()),
            place: Place::new(latitude, longitude).text,
            id,
            name,
            latitude,
            longitude,
            admin1,
            country,
            country_code,
            timezone,
        }
    }
}

/// Why a search gave no list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchError {
    /// No answer arrived: no connection, no name resolution, a TLS failure
    /// or a timeout.
    Network,
    /// The service answered with a status other than 200, a redirect
    /// included, since redirects are not followed.
    Service(u16),
    /// The service answered 200 with a body that does not read.
    Data,
}

/// What one search gave.
pub type Outcome = Result<Vec<GeoResult>, SearchError>;

/// The place search.
pub trait Geocoder: Send + Sync {
    /// Searches for `text`, which is already trimmed. Waits for the answer,
    /// so the applet calls it off its update and view.
    fn search(&self, text: &str) -> Outcome;

    /// The credit line that the service's terms ask to be shown wherever
    /// its results are.
    fn attribution(&self) -> String;

    /// How the service names itself on the About page, so that the page
    /// names none.
    fn source(&self) -> crate::about::Source;
}

/// The geocoder that the applet uses, sending its requests through a real
/// HTTP client of its own.
pub fn geocoder() -> Arc<dyn Geocoder> {
    Arc::new(open_meteo::OpenMeteo::new(Box::new(RealTransport::new())))
}

/// The label of a result: the name, then the state when there is one that
/// is not the name itself, then the country, as in `Denver, Colorado,
/// United States` in English. The names are the service's own; only the
/// way they are joined follows the language in use.
pub fn label(name: &str, admin1: Option<&str>, country: Option<&str>) -> String {
    let name = name.to_owned();
    let region = admin1.filter(|a| *a != name).map(str::to_owned);
    let country = country.map(str::to_owned);
    match (region, country) {
        (Some(region), Some(country)) => fl!(
            "settings-result-label-region-country",
            name = name,
            region = region,
            country = country
        ),
        (Some(region), None) => fl!("settings-result-label-region", name = name, region = region),
        (None, Some(country)) => {
            fl!(
                "settings-result-label-country",
                name = name,
                country = country
            )
        }
        (None, None) => name,
    }
}

/// The message that the settings page shows for the outcome of a search
/// for `text`, or none when there are results to list.
pub fn message(text: &str, outcome: &Outcome) -> Option<String> {
    match outcome {
        Ok(results) if results.is_empty() => {
            Some(fl!("settings-search-none", text = text.to_owned()))
        }
        Ok(_) => None,
        Err(error) => Some(error_message(error)),
    }
}

/// The message of a search that failed, as the settings page and the
/// About page show it, in the language in use.
pub fn error_message(error: &SearchError) -> String {
    match error {
        SearchError::Network => fl!("settings-search-error-network"),
        SearchError::Service(status) => {
            fl!("settings-search-error-service", status = status.to_string())
        }
        SearchError::Data => fl!("settings-search-error-data"),
    }
}

/// A geocoder for the tests whose transport serves recorded answers.
#[cfg(test)]
pub fn recorded(transport: Box<dyn crate::http::Transport>) -> Arc<dyn Geocoder> {
    Arc::new(open_meteo::OpenMeteo::new(transport))
}

#[cfg(test)]
mod tests {
    use super::*;

    // A result with a state that differs from its name and a country lists
    // all three; a state equal to the name is left out, and with neither
    // the name stands alone.
    #[test]
    fn the_label_joins_name_state_and_country() {
        crate::i18n::testing::english();
        assert_eq!(
            label("Denver", Some("Colorado"), Some("United States")),
            "Denver, Colorado, United States"
        );
        assert_eq!(
            label("New York", Some("New York"), Some("United States")),
            "New York, United States"
        );
        assert_eq!(
            label("Kremmling Reservoir", None, None),
            "Kremmling Reservoir"
        );
    }

    /// The words that name the service, which only this folder and the
    /// files of the same service's forecast provider may hold.
    const SERVICE_WORDS: [&str; 4] = ["open-meteo", "open_meteo", "openmeteo", "geonames"];

    // Every source file outside this folder is read, in any case, for the
    // words that name the service; none has one. The settings page takes
    // the attribution text from the interface instead. The same service
    // also gives a forecast, so its forecast provider's folder and the
    // provider layer's common file, which makes that provider, may name
    // it too; no other file of the provider layer may.
    #[test]
    fn no_source_outside_the_geocoder_names_the_service() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let allowed = [
            src.join("geocoder"),
            src.join("provider/open_meteo"),
            src.join("provider/mod.rs"),
        ];
        let mut files = vec![src.clone()];
        let mut found = Vec::new();
        let mut read = 0;
        while let Some(path) = files.pop() {
            if allowed.contains(&path) {
                continue;
            }
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap().to_lowercase();
            read += 1;
            for word in SERVICE_WORDS {
                if text.contains(word) {
                    found.push(format!("{}: {word}", path.display()));
                }
            }
        }
        assert!(read > 10, "only {read} source files were read");
        assert!(found.is_empty(), "{found:?}");
    }

    // The source files of the About page, its state and its drawing, are
    // read in any case for the words that name the place search; none has
    // one, so the name on the page comes from the geocoder alone. The test
    // of the provider's names covers the forecast's service in the same
    // files. `no_source_outside_the_geocoder_names_the_service` reads these
    // files too, but it keeps a list of the files allowed to name the
    // service; this test names the About page's own files, so one of them
    // added to that list by mistake still fails here.
    #[test]
    fn the_about_page_names_no_place_search_in_its_own_code() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for file in ["about.rs", "applet/about_ui.rs"] {
            let text = std::fs::read_to_string(src.join(file))
                .unwrap()
                .to_lowercase();
            for word in SERVICE_WORDS {
                assert!(!text.contains(word), "{file}: {word}");
            }
        }
    }
}
