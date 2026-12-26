//! Only the provider layer knows which weather services the applet uses.
//!
//! Each provider lives in its own folder under `src/provider/`, and the
//! layer's common file `src/provider/mod.rs` makes the provider in use.
//! Every other source file reaches the weather only through the provider
//! interface, so that one service can replace another without changes
//! elsewhere. This test reads every other source file and fails on any
//! mention of either forecast service, in any letter case, in code, strings
//! or comments. The second service shares its name with the place search,
//! so the files of the place search may name that one.

mod common;
#[path = "common/walk.rs"]
mod walk;

use common::product_path;
use std::path::{Path, PathBuf};
use walk::files_under;

/// The names of the service that no file outside the provider layer uses.
const NAMES: [&str; 4] = ["nws", "weather.gov", "noaa", "national weather service"];

/// Whether a file may name a provider: the common file of the layer, or a
/// file inside a provider's own folder.
fn may_name_a_provider(relative: &Path) -> bool {
    let provider = Path::new("provider");
    relative == provider.join("mod.rs")
        || (relative.starts_with(provider) && relative.components().count() > 2)
}

/// The names of `names` that `text` holds, in any letter case. Both checks
/// below find names with this one function, so that the assertions on it
/// also prove what the checks find in the source files.
fn names_in(names: &[&'static str], text: &str) -> Vec<&'static str> {
    let text = text.to_lowercase();
    names
        .iter()
        .copied()
        .filter(|name| text.contains(name))
        .collect()
}

/// Reads every source file under `src/` that `may_name` does not exempt for
/// `names`. Returns the paths read, from `src/`, and one line "path: name"
/// for each name found.
fn source_files_naming(
    names: &[&'static str],
    may_name: fn(&Path) -> bool,
) -> (Vec<PathBuf>, Vec<String>) {
    let src = product_path("src");
    let mut checked = Vec::new();
    let mut found = Vec::new();
    for path in files_under(&src) {
        let relative = path.strip_prefix(&src).unwrap();
        if may_name(relative) {
            continue;
        }
        checked.push(relative.to_path_buf());
        let text = std::fs::read_to_string(&path).unwrap();
        for name in names_in(names, &text) {
            found.push(format!("{}: {name}", relative.display()));
        }
    }
    (checked, found)
}

// Every source file outside the provider layer is free of the service's
// names, and there are such files to check. The file of the alert model,
// which also orders the alert levels, is among them, since the code that
// holds and orders alerts must work the same for every service. So are
// the two files of the About page, which shows the service's name as the
// provider gives it.
#[test]
fn no_source_file_outside_the_provider_layer_names_a_provider() {
    let (checked, found) = source_files_naming(&NAMES, may_name_a_provider);
    assert!(checked.len() >= 4, "only {} files checked", checked.len());
    assert!(checked.contains(&Path::new("provider").join("alerts.rs")));
    assert!(checked.contains(&Path::new("about.rs").to_path_buf()));
    assert!(checked.contains(&Path::new("applet").join("about_ui.rs")));
    assert!(found.is_empty(), "{found:?}");
}

/// The names of the second forecast service, which shares its name with
/// the place search; the address of its forecast holds the first name.
const SECOND_SERVICE_NAMES: [&str; 3] = ["open-meteo", "open_meteo", "openmeteo"];

/// Whether a file may name the second service: any file of the provider
/// layer, or of the place search, whose service has the same name.
fn may_name_the_second_service(relative: &Path) -> bool {
    relative.starts_with("provider") || relative.starts_with("geocoder")
}

// Every source file outside the provider layer and the place search is
// free of the second service's names, in any letter case, and the check
// finds each name, the address of the forecast among them.
#[test]
fn no_source_file_outside_the_provider_layer_names_the_second_service() {
    let (checked, found) = source_files_naming(&SECOND_SERVICE_NAMES, may_name_the_second_service);
    assert!(checked.len() >= 4, "only {} files checked", checked.len());
    assert!(found.is_empty(), "{found:?}");

    let named = |text| names_in(&SECOND_SERVICE_NAMES, text);
    assert_eq!(
        named(r#"let file = "Open-Meteo-forecast.json";"#),
        ["open-meteo"]
    );
    assert_eq!(named("mod open_meteo;"), ["open_meteo"]);
    assert_eq!(named("// OpenMeteo"), ["openmeteo"]);
    assert_eq!(
        named("https://api.open-meteo.com/v1/forecast"),
        ["open-meteo"]
    );
    assert!(named("let view = forecast.current;").is_empty());
    assert!(may_name_the_second_service(Path::new(
        "provider/open_meteo/request.rs"
    )));
    assert!(may_name_the_second_service(Path::new("geocoder/mod.rs")));
    assert!(!may_name_the_second_service(Path::new("cache.rs")));
    assert!(!may_name_the_second_service(Path::new("disk_cache.rs")));
}

// The check finds each name in any letter case, and lets only the common
// file and the providers' folders name a provider.
#[test]
fn the_check_finds_each_name_and_allows_only_the_provider_layer() {
    let named = |text| names_in(&NAMES, text);
    assert_eq!(named(r#"let id = "NWS";"#), ["nws"]);
    assert_eq!(named("https://API.Weather.gov/points"), ["weather.gov"]);
    assert_eq!(named("// from Noaa"), ["noaa"]);
    assert_eq!(
        named("the National Weather Service"),
        ["national weather service"]
    );
    assert!(named("let view = forecast.current;").is_empty());

    assert!(may_name_a_provider(Path::new("provider/mod.rs")));
    assert!(may_name_a_provider(Path::new("provider/nws/model.rs")));
    assert!(!may_name_a_provider(Path::new("provider/cache.rs")));
    assert!(!may_name_a_provider(Path::new("applet.rs")));
    assert!(!may_name_a_provider(Path::new("testing.rs")));
}
