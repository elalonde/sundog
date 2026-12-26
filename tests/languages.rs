//! The languages of the applet: the crates that load its Fluent catalogs,
//! the English catalog, and the choice of the language at start.
//!
//! Each language has one catalog, `<tag>/sundog.ftl` in the catalog
//! folder. English is the
//! reference that every other catalog translates a part of.

#[path = "common/cargo_files.rs"]
mod cargo_files;
#[path = "common/command.rs"]
mod command;
mod common;
#[path = "common/make.rs"]
mod make;
#[path = "common/read.rs"]
mod read;
#[path = "common/scratch.rs"]
mod scratch;
#[path = "common/walk.rs"]
mod walk;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::Command;

use cargo_files::{dependency, lock_versions};
use command::{Run, run};
use common::{ROOT, product_path};
use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{I18nAssets, LanguageLoader};
use make::make;
use read::read;
use scratch::{scratch, write};
use walk::files_under;

/// The line that the applet logs for each start, before the tags chosen. It
/// starts with the program's name, which tells the applet's lines from those
/// of other programs in the same log.
const LANGUAGE_LINE: &str = "cosmic-ext-applet-sundog: language: ";

/// Copies a folder and everything in it.
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Starts an applet binary with only the given locale variables and a home
/// folder of its own, the new scratch folder `home`, so that nothing of the
/// account that runs the test reaches it. Each caller names a different
/// folder: the tests run at the same time, and a shared one would be
/// emptied under the applet of the other test. With no display the applet
/// stops as soon as it tries to open its window, after it has chosen its
/// language.
#[track_caller]
fn start(binary: &Path, home: &str, variables: &[(&str, &str)]) -> Run {
    let home = scratch(home);
    run(Command::new(binary)
        .env_clear()
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_RUNTIME_DIR", &home)
        .envs(variables.iter().copied()))
}

/// The tags of the language line that a start logged.
#[track_caller]
fn logged_tags(applet: &Run) -> String {
    let log = &applet.stderr;
    let lines: Vec<&str> = log
        .lines()
        .filter_map(|line| line.strip_prefix(LANGUAGE_LINE))
        .collect();
    assert_eq!(lines.len(), 1, "not one language line in:\n{log}");
    lines[0].to_owned()
}

/// One catalog file, handed to the Fluent loader whatever path it asks for.
struct OneCatalog(Vec<u8>);

impl I18nAssets for OneCatalog {
    fn get_files(&self, _file_path: &str) -> Vec<Cow<'_, [u8]>> {
        vec![Cow::Borrowed(&self.0)]
    }

    fn filenames_iter(&self) -> Box<dyn Iterator<Item = String> + '_> {
        Box::new(std::iter::empty())
    }
}

/// The three crates that load and check the catalogs, each with the version
/// requirement that libcosmic declares for it at the pinned commit. The
/// applet uses the same crates as libcosmic, so a version outside these
/// requirements would put a second copy of a crate into the tree.
const CRATES: [(&str, &str); 3] = [
    ("i18n-embed", "0.16.0"),
    ("i18n-embed-fl", "0.10"),
    ("rust-embed", "8.13.0"),
];

/// Whether a version meets a caret requirement as Cargo reads a plain
/// version: at least the requirement, and the same first number that is not
/// zero, or the same first two numbers when the first is zero.
fn meets(version: &str, requirement: &str) -> bool {
    let parse = |text: &str| -> Vec<u64> { text.split('.').map(|n| n.parse().unwrap()).collect() };
    let have = parse(version);
    let mut want = parse(requirement);
    want.resize(3, 0);
    let fixed = if want[0] == 0 { 2 } else { 1 };
    have[..fixed] == want[..fixed] && have >= want
}

// Each of the three crates is pinned in Cargo.toml with `=` at the one
// version that Cargo.lock holds for it, that version meets libcosmic's
// requirement, the Fluent loader is asked for with only its Fluent feature,
// and the third-party notices list the crate with its licence.
#[test]
fn the_crates_of_the_catalogs_are_pinned_at_the_locked_versions() {
    let manifest = read("Cargo.toml");
    let lock = read("Cargo.lock");
    let notices = read("THIRD-PARTY.md");
    for (name, requirement) in CRATES {
        let versions = lock_versions(&lock, name);
        assert_eq!(versions.len(), 1, "Cargo.lock holds {name} as {versions:?}");
        let version = &versions[0];
        assert!(
            meets(version, requirement),
            "{name} {version} is outside libcosmic's requirement {requirement}"
        );
        let pin = format!("\"={version}\"");
        let value = dependency(&manifest, name);
        if name == "i18n-embed" {
            assert_eq!(
                value,
                format!(
                    "{{ version = {pin}, default-features = false, features = [\"fluent-system\"] }}"
                )
            );
        } else {
            assert_eq!(value, pin, "Cargo.toml does not pin {name}");
        }
        let row = format!("| {name} | {version} | MIT | crates.io |");
        assert!(notices.contains(&row), "THIRD-PARTY.md lacks the row {row}");
    }
}

// The reading of a requirement: a version below it or with another leading
// number fails, the same or a later compatible version passes.
#[test]
fn a_version_meets_a_requirement_as_cargo_reads_it() {
    assert!(meets("0.10.1", "0.10"));
    assert!(meets("8.14.0", "8.13.0"));
    assert!(!meets("8.12.9", "8.13.0"));
    assert!(!meets("0.11.0", "0.10"));
    assert!(!meets("9.0.0", "8.13.0"));
}

/// Whether a line is a Fluent comment: one to three `#`, then a space or
/// the end of the line.
fn is_comment(line: &str) -> bool {
    let text = line.trim_start_matches('#');
    (1..=3).contains(&(line.len() - text.len())) && (text.is_empty() || text.starts_with(' '))
}

/// Whether a text is a message ID: a lowercase letter, then lowercase
/// letters, digits and hyphens. A term starts with a hyphen and so is none.
fn is_message_id(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The ID and the text of a one-line message of a catalog, or None for a
/// line of any other form.
fn message_line(line: &str) -> Option<(&str, &str)> {
    line.split_once(" = ").filter(|(id, _)| is_message_id(id))
}

/// The number of English messages, which the table of English texts and the
/// English catalog both hold. It is written out here, so that a message
/// lost from both at once still fails.
const ENGLISH_MESSAGES: usize = 392;

/// The table of English texts, as (ID, text) in its order, checked for its
/// header and its number of rows.
#[track_caller]
fn english_table() -> Vec<(String, String)> {
    let table = read("tests/data/expected/loc/en.tsv");
    let mut rows = table.lines();
    assert_eq!(rows.next(), Some("id\ttext"));
    let messages: Vec<(String, String)> = rows
        .map(|row| {
            let (id, text) = row.split_once('\t').unwrap();
            (id.to_owned(), text.to_owned())
        })
        .collect();
    assert_eq!(messages.len(), ENGLISH_MESSAGES);
    messages
}

// The English catalog holds exactly the messages of the table of English
// texts, each ID with its text, on one line each, and nothing else but
// comments and blank lines. A term, an attribute or a select expression
// would need a line of another form, so there is none. Fluent parses every
// message line into a message with a value and no attribute, in the same
// order, so no line is lost to a syntax error.
#[test]
fn the_english_catalog_holds_exactly_the_english_messages() {
    let mut expected = english_table();

    let catalog = read("i18n/en/sundog.ftl");
    let mut messages: Vec<(String, String)> = Vec::new();
    for (number, line) in catalog.lines().enumerate() {
        if line.is_empty() || is_comment(line) {
            continue;
        }
        let message = message_line(line).filter(|(_, text)| !text.is_empty());
        let Some((id, text)) = message else {
            panic!("line {} is no one-line message: {line}", number + 1);
        };
        messages.push((id.to_owned(), text.to_owned()));
    }
    let ids: Vec<String> = messages.iter().map(|(id, _)| id.clone()).collect();

    let english: LanguageIdentifier = "en".parse().unwrap();
    let loader = FluentLanguageLoader::new("sundog", english.clone());
    loader
        .load_languages(
            &OneCatalog(catalog.into_bytes()),
            std::slice::from_ref(&english),
        )
        .unwrap();
    let parsed: Vec<String> = loader.with_message_iter(&english, |iter| {
        iter.map(|message| {
            assert!(message.value.is_some(), "{} has no text", message.id.name);
            assert!(
                message.attributes.is_empty(),
                "{} has attributes",
                message.id.name
            );
            message.id.name.to_owned()
        })
        .collect()
    });
    assert_eq!(parsed, ids, "Fluent does not read the same messages");

    messages.sort();
    expected.sort();
    assert_eq!(messages, expected);
}

/// The message IDs that the `fl!` calls of a source text name: the string
/// that opens the call, after any spaces and line breaks. Comment lines are
/// left out, so that an ID named only in an explanation counts as unused.
/// A call whose first argument is not a string, as inside the macro itself,
/// names no ID.
fn ids_of_calls(source: &str) -> Vec<String> {
    let code: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut ids = Vec::new();
    for (_, after) in code
        .match_indices("fl!(")
        .map(|(at, _)| code.split_at(at + 4))
    {
        let Some(literal) = after.trim_start().strip_prefix('"') else {
            continue;
        };
        let (id, _) = literal.split_once('"').unwrap();
        ids.push(id.to_owned());
    }
    ids
}

// Every message of the English catalog is shown somewhere: the IDs that
// the fl! calls of every file under src/ name, in each folder below it,
// are exactly the IDs of the table of English texts. An ID that no call
// uses fails here, and so does a call whose ID the table lacks, which the
// build check of fl! refuses already. Reading the calls of only some
// folders would leave the IDs of the others unused.
#[test]
fn the_fl_calls_of_the_code_use_exactly_the_english_messages() {
    let english: std::collections::BTreeSet<String> =
        english_table().into_iter().map(|(id, _)| id).collect();
    assert_eq!(english.len(), ENGLISH_MESSAGES);

    let mut files = files_under(&product_path("src"));
    files.retain(|file| file.extension().is_some_and(|end| end == "rs"));
    let mut used = std::collections::BTreeSet::new();
    for file in &files {
        used.extend(ids_of_calls(&std::fs::read_to_string(file).unwrap()));
    }
    let unused: Vec<&String> = english.difference(&used).collect();
    let unknown: Vec<&String> = used.difference(&english).collect();
    assert!(unused.is_empty(), "no fl! call uses {unused:?}");
    assert!(unknown.is_empty(), "the English table lacks {unknown:?}");
}

// The reading of the calls finds an ID after a line break, in a call that
// names its macro by path, and with variables; it finds none in a comment
// line or in a call whose first argument is not a string.
#[test]
fn the_ids_of_the_calls_are_read_from_code_only() {
    let source = "let a = fl!(\n    \"hour-text-temp\",\n    temp = t,\n);\n\
                  let b = crate::i18n::fl!(\"hour-now\");\n\
                  /// as `fl!(\"popup-back-to-now\")`\n\
                  // fl!(\"settings-title\")\n\
                  i18n_embed_fl::fl!($crate::i18n::language(), $id)\n";
    assert_eq!(ids_of_calls(source), ["hour-text-temp", "hour-now"]);
}

// Started in the C locale with a value in LANGUAGE, the applet logs that it
// chose English alone, whatever catalogs exist: LANGUAGE is not read in the
// C locale.
#[test]
fn the_start_logs_the_language_it_chose() {
    let binary = Path::new(env!("CARGO_BIN_EXE_cosmic-ext-applet-sundog"));
    let output = start(
        binary,
        "language-start-home",
        &[("LANG", "C.UTF-8"), ("LANGUAGE", "de")],
    );
    assert_eq!(logged_tags(&output), "en");
}

// A release build carries the catalogs inside the binary, so that the
// installed applet reads no catalog file. rust-embed decides this by debug
// assertions: with them on it reads the catalog folder at run time, with
// them off it builds the files in. So the applet is built here with debug
// assertions off for its own crate and the crates that use the derive, from
// a copy of the tree whose catalog folder also holds the test catalog `eo`,
// and the copy's catalog folder is renamed before the binary
// runs. Started with LANG=eo, the binary still chooses `eo` and English.
// The build has a target folder of its own, kept from run to run, so that
// later runs build only the applet's own crate again.
#[test]
fn a_build_without_debug_assertions_reads_no_catalog_file() {
    let tree = scratch("embedded-catalogs/tree");
    for file in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        "i18n.toml",
    ] {
        std::fs::copy(product_path(file), tree.join(file)).unwrap();
    }
    for folder in ["src", "data", "i18n"] {
        copy_tree(&product_path(folder), &tree.join(folder));
    }
    copy_tree(&product_path("tests/data/loc/eo"), &tree.join("i18n/eo"));

    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let target = tree.parent().unwrap().join("target");
    run(Command::new(cargo)
        .current_dir(&tree)
        .args([
            "build",
            "--locked",
            "--offline",
            "--bin",
            "cosmic-ext-applet-sundog",
        ])
        .args([
            "--config",
            "profile.dev.package.cosmic-ext-applet-sundog.debug-assertions=false",
            // rust-embed's own types change with the same setting, so it
            // and libcosmic, which uses its derive too, must agree with the
            // code that the derive writes.
            "--config",
            "profile.dev.package.libcosmic.debug-assertions=false",
            "--config",
            "profile.dev.package.rust-embed.debug-assertions=false",
            "--config",
            "profile.dev.package.rust-embed-utils.debug-assertions=false",
        ])
        .arg("--target-dir")
        .arg(&target))
    .passed();

    std::fs::rename(tree.join("i18n"), tree.join("i18n-moved")).unwrap();
    let binary = target.join("debug/cosmic-ext-applet-sundog");
    let output = start(&binary, "embedded-catalogs-home", &[("LANG", "eo")]);
    assert_eq!(logged_tags(&output), "eo, en");
}

/// The rows of a tab-separated table of the recorded data, each as its
/// cells, without the header.
fn table_rows(file: &str) -> Vec<Vec<String>> {
    read(&format!("tests/data/{file}"))
        .lines()
        .skip(1)
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect()
}

// Each faulty catalog is laid out beside the product's English catalog in a
// folder of its own, as the table of faulty cases lists its folders; a
// folder that git cannot keep, because it holds no file, is made empty. The
// catalog report then exits 0 for every case, a broken line and a file that
// is not UTF-8 included, and prints exactly the one line of the report
// table: the folders that are no tag or hold no catalog print nothing.
#[test]
fn the_catalog_report_prints_one_line_and_passes_for_each_faulty_catalog() {
    let mut cases: Vec<(String, String)> = table_rows("expected/loc/fallback.tsv")
        .into_iter()
        .map(|row| (row[0].clone(), row[1].clone()))
        .collect();
    cases.dedup();
    let expected = table_rows("expected/loc/report.tsv");
    assert_eq!(expected.len(), 9);
    assert_eq!(cases.len(), expected.len());

    for row in expected {
        let (case, line) = (&row[0], &row[1]);
        let folders = &cases.iter().find(|(name, _)| name == case).unwrap().1;
        let folder = scratch(&format!("catalog-report-{case}"));
        write(&folder.join("en/sundog.ftl"), &read("i18n/en/sundog.ftl"));
        let source = product_path("tests/data/loc/faulty").join(case);
        for name in folders.split(',') {
            std::fs::create_dir(folder.join(name)).unwrap();
            let file = source.join(name).join("sundog.ftl");
            if file.exists() {
                std::fs::copy(&file, folder.join(name).join("sundog.ftl")).unwrap();
            }
        }

        let report = catalog_report(&folder);
        assert_eq!(report, format!("{line}\n"), "case {case}");
    }
}

/// The first line of every catalog other than English.
const TRANSLATION_FIRST_LINE: &str = "# machine-assisted; corrections are welcome";

/// A new catalog folder `name` that holds the English catalog and, under
/// the test tag `eo`, a stand-in translation: the first line of a
/// translation, then the message lines of the English catalog, less the
/// message `left_out` when one is named. The stand-in keeps the English
/// texts, so it differs from English only by the messages it lacks.
fn stand_in_translation(name: &str, left_out: Option<&str>) -> PathBuf {
    let folder = scratch(name);
    let english = read("i18n/en/sundog.ftl");
    write(&folder.join("en/sundog.ftl"), &english);
    let mut text = format!("{TRANSLATION_FIRST_LINE}\n");
    for line in english.lines() {
        let Some((id, _)) = message_line(line) else {
            continue;
        };
        if Some(id) != left_out {
            text.push_str(line);
            text.push('\n');
        }
    }
    write(&folder.join("eo/sundog.ftl"), &text);
    folder
}

/// The output of the catalog report on the catalog folder `folder`.
#[track_caller]
fn catalog_report(folder: &Path) -> String {
    run(Command::new("bash")
        .arg(product_path("tools/catalog-report.sh"))
        .arg(folder))
    .passed()
    .stdout
}

// The count of entries in the catalog report is taken from the English
// catalog, so that a translation that lacks a message shows the gap. A
// stand-in translation with every English message reports all of them,
// and one that lacks a single message reports one fewer of the same
// total; the total is counted here from the English catalog itself, so a
// new English message changes no number in this test.
#[test]
fn the_catalog_report_counts_a_translation_against_the_english_messages() {
    let ids: Vec<String> = read("i18n/en/sundog.ftl")
        .lines()
        .filter_map(message_line)
        .map(|(id, _)| id.to_owned())
        .collect();
    let total = ids.len();
    assert!(total > 1);

    let whole = stand_in_translation("catalog-report-whole", None);
    assert_eq!(
        catalog_report(&whole),
        format!("catalog eo: {total} of {total} entries, 0 unknown, 0 lines that do not parse\n")
    );

    let lacking = stand_in_translation("catalog-report-lacking", Some(&ids[0]));
    assert_eq!(
        catalog_report(&lacking),
        format!(
            "catalog eo: {} of {total} entries, 0 unknown, 0 lines that do not parse\n",
            total - 1
        )
    );
}

// `make lang-fit`, handed a stand-in translation whose texts are the
// English ones in place of the shipped catalogs, passes: a translation no
// longer than English cuts no text of any page. The target is run as the
// maintainer runs it, so a change of the target that breaks it fails here
// too, and it must run its one check: a target that names a test the
// binary lacks would pass without measuring anything.
#[test]
fn make_lang_fit_passes_on_a_translation_with_the_english_texts() {
    let folder = stand_in_translation("lang-fit-english", None);
    let text = run(make(Path::new(ROOT))
        .arg("lang-fit")
        .env("SUNDOG_FIT_CATALOGS", &folder))
    .passed()
    .text();
    assert!(text.contains("test result: ok. 1 passed;"), "{text}");
}
