//! Values of Cargo.toml and Cargo.lock, read line by line.
//!
//! Each test program that takes in this file uses some of these readers and
//! not others, so the compiler's warning of an unused one is turned off for
//! this file alone.
#![allow(dead_code)]

/// The application's own crate, as Cargo.lock names it.
const OWN_CRATE: &str = "cosmic-ext-applet-sundog";

/// The value of `key = "..."` in the first line of `text` that sets it.
pub fn toml_string(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim() == key).then(|| value.trim().trim_matches('"').to_string())
    })
}

/// What Cargo.toml asks for the dependency `name`, as it is written after
/// the `=`: a version in quotes, or an inline table such as
/// `{ version = "1.1", features = ["std"] }`. The crate has one line in the
/// whole file, and that line is in the main list of dependencies.
#[track_caller]
pub fn dependency(manifest: &str, name: &str) -> String {
    let start = format!("{name} = ");
    let count = manifest
        .lines()
        .filter(|line| line.starts_with(&start))
        .count();
    assert_eq!(count, 1, "Cargo.toml has not one line for {name}");
    table(manifest, "dependencies")
        .lines()
        .find_map(|line| line.strip_prefix(&start))
        .unwrap_or_else(|| panic!("the line for {name} is not in [dependencies]"))
        .to_string()
}

/// The lines of the table `[name]` of a TOML text, from its header to the
/// next header. A text without the table fails the test.
#[track_caller]
pub fn table<'a>(text: &'a str, name: &str) -> &'a str {
    let rest = text
        .split(&format!("[{name}]"))
        .nth(1)
        .unwrap_or_else(|| panic!("the text has no [{name}]"));
    rest.split("\n[").next().unwrap()
}

/// The version of the application's own entry of Cargo.lock: the one entry
/// of its name with no source, since a crate from a registry or a
/// repository has one.
#[track_caller]
pub fn own_lock_version(lock: &str) -> String {
    let own: Vec<String> = lock_packages(lock, OWN_CRATE)
        .into_iter()
        .filter(|block| toml_string(block, "source").is_none())
        .collect();
    assert_eq!(own.len(), 1, "Cargo.lock has {} own entries", own.len());
    toml_string(&own[0], "version").expect("the own entry of Cargo.lock has no version")
}

/// The `[[package]]` blocks of Cargo.lock whose name is `name`.
pub fn lock_packages(lock: &str, name: &str) -> Vec<String> {
    lock.split("[[package]]")
        .filter(|block| toml_string(block, "name").as_deref() == Some(name))
        .map(str::to_string)
        .collect()
}

/// The version of each locked package named `name`.
pub fn lock_versions(lock: &str, name: &str) -> Vec<String> {
    lock_packages(lock, name)
        .iter()
        .filter_map(|block| toml_string(block, "version"))
        .collect()
}
