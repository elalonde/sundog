//! Checks of the app icon, which a package installs beside the binary in
//! three sizes, and of the two files that name it. A wrong byte or name
//! builds and runs fine and only shows in a store or in COSMIC Settings, so
//! the tests pin them on every commit. The rest of the metainfo file's text
//! is checked with the other build files, under `tests/`.

use crate::testing::{names_in, overlay};
use std::path::Path;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const APP_ID: &str = "io.github.elalonde.sundog";

fn read(name: &str) -> String {
    std::fs::read_to_string(Path::new(ROOT).join(name))
        .unwrap_or_else(|error| panic!("cannot read {name}: {error}"))
}

fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

// The app icon is installed in three sizes: the full drawing as the
// scalable icon, which serves 32 px and up, and the small drawing, with
// thicker rays and no mouth, at 16 and 24 px, where the icon theme lookup
// takes the nearest size. Each file is a byte copy of its drawing, so the
// full drawing at 16 px fails here, and so does a fourth size.
#[test]
fn app_icons_are_the_two_drawings_in_their_sizes() {
    let full = bytes(&overlay("icons/app/b-sun-pup.svg"));
    let small = bytes(&overlay("icons/app/b-sun-pup-small.svg"));
    assert_ne!(full, small);
    for (size, drawing) in [("scalable", &full), ("16x16", &small), ("24x24", &small)] {
        let path = Path::new(ROOT).join(format!("data/icons/hicolor/{size}/apps/{APP_ID}.svg"));
        assert!(
            bytes(&path) == *drawing,
            "{} is not its drawing",
            path.display()
        );
    }
    let folders = names_in(Path::new(ROOT).join("data/icons/hicolor"));
    assert_eq!(folders, ["16x16", "24x24", "scalable"]);
}

// The desktop entry and the metainfo file both name the app icon by the
// app ID, which is the name the three icon files are installed under, so
// that COSMIC Settings and a store find the same icon.
#[test]
fn desktop_entry_and_metainfo_name_the_app_icon() {
    let entry = read(&format!("data/{APP_ID}.desktop"));
    let icons: Vec<&str> = entry
        .lines()
        .filter_map(|line| line.strip_prefix("Icon="))
        .collect();
    assert_eq!(icons, [APP_ID]);
    let metainfo = read(&format!("data/{APP_ID}.metainfo.xml"));
    assert_eq!(
        metainfo.matches("<icon ").count(),
        1,
        "the metainfo file names one icon"
    );
    assert!(metainfo.contains(&format!("<icon type=\"stock\">{APP_ID}</icon>")));
}

// The metainfo and the desktop file stay English only: the metainfo has
// no field marked with a language, and no key of the desktop file names
// one, as `Name[eo]` would.
#[test]
fn the_metainfo_and_the_desktop_file_hold_no_translation() {
    let read = |file: String| {
        let path = format!("{}/data/{file}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    };
    let metainfo = read(format!("{APP_ID}.metainfo.xml"));
    assert!(metainfo.contains("<summary>"), "not the metainfo");
    assert!(!metainfo.contains("xml:lang"));
    let desktop = read(format!("{APP_ID}.desktop"));
    let keys: Vec<&str> = desktop
        .lines()
        .filter_map(|line| line.split_once('=').map(|(key, _)| key))
        .collect();
    assert!(keys.contains(&"Name"), "not the desktop file");
    for key in keys {
        assert!(!key.contains('['), "{key}");
    }
}
