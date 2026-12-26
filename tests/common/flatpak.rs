//! The Flatpak manifest of the application, as the build tests read it.

use crate::read::read;
use serde_json::Value;

/// The path of the manifest in the tree.
pub const MANIFEST: &str = "flatpak/io.github.elalonde.sundog.json";

/// The text of the manifest.
pub fn manifest_text() -> String {
    read(MANIFEST)
}

/// The manifest, read as JSON.
pub fn manifest() -> Value {
    serde_json::from_str(&manifest_text()).expect("the manifest is not JSON")
}
