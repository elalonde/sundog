//! Tests of the `comment-lint` stage of `make check`, `tools/comment-lint.sh`,
//! on small made-up trees under `target/`. The stage reads comments and docs
//! for what only the project's private records explain, such as an internal
//! name: a short word with a digit that names a piece of work there. It reads
//! every file for the private terms, such as host names, which come from a list
//! outside the product. The recorded answers and computed results under
//! `tests/data/` are not prose, so only the private terms are looked for there.

#[path = "common/command.rs"]
mod command;
mod common;
#[path = "common/scratch.rs"]
mod scratch;

use command::{Run, run};
use common::product_path;
use scratch::{scratch, write};
use std::path::PathBuf;
use std::process::Command;

/// A made-up private term, written to the tree's own terms file.
const TERM: &str = "quillbramble";

struct Tree {
    root: PathBuf,
}

impl Tree {
    /// A new tree with the pattern file of the product and a terms file that
    /// holds `TERM`, outside the tree.
    fn new(test: &str) -> Self {
        let base = scratch(&format!("comment-lint/{test}"));
        let root = base.join("tree");
        let patterns = "tools/comment-lint-patterns.txt";
        std::fs::create_dir_all(root.join("tools")).unwrap();
        std::fs::copy(product_path(patterns), root.join(patterns)).unwrap();
        write(&base.join("terms.txt"), &format!("{TERM}\n"));
        Tree { root }
    }

    #[track_caller]
    fn write(&self, name: &str, text: &str) {
        write(&self.root.join(name), text);
    }

    #[track_caller]
    fn lint(&self) -> Run {
        run(Command::new(product_path("tools/comment-lint.sh"))
            .arg(&self.root)
            .env("LINT_TERMS", self.root.parent().unwrap().join("terms.txt"))
            .env_remove("CI"))
    }
}

/// A geocoder field name, which has the shape of an internal name. It is put
/// together at run time so that this file itself holds no such word.
fn admin_field() -> String {
    format!("admin{}", 1)
}

/// A word with the shape of an internal name, put together at run time for
/// the same reason.
fn internal_name() -> String {
    format!("p{}i{}", 1, 1)
}

// A recorded answer under tests/data that holds the geocoder's field name
// passes; the same answer with a private term in it fails, naming the file.
#[test]
fn recorded_answers_are_read_for_private_terms_only() {
    let tree = Tree::new("data");
    let answer = format!(
        "{{\"name\": \"Denver\", \"{}\": \"Colorado\"}}\n",
        admin_field()
    );
    tree.write("tests/data/geo/denver.json", &answer);
    tree.lint().passed();

    tree.write(
        "tests/data/geo/denver.json",
        &answer.replace("Colorado", TERM),
    );
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    assert!(text.contains("tests/data/geo/denver.json"), "{text}");
    assert!(text.contains("private term"), "{text}");
}

// A catalog of another language is not read at all: a private term and the
// shape of an internal name in the German and the Esperanto catalogs, in the
// catalog folder and among the test data, pass. The same words in the English
// catalog fail, naming it, so English is still read in full.
#[test]
fn only_the_english_catalog_is_read() {
    let tree = Tree::new("catalogs");
    let english = "hour-now = Now\n";
    let foreign = format!("# {}\nhour-now = {TERM}\n", admin_field());
    tree.write("i18n/en/sundog.ftl", english);
    tree.write("i18n/de/sundog.ftl", &foreign);
    tree.write("tests/data/loc/eo/sundog.ftl", &foreign);
    tree.lint().passed();

    tree.write("i18n/en/sundog.ftl", &format!("{english}{foreign}"));
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    assert!(text.contains("i18n/en/sundog.ftl"), "{text}");
    assert!(!text.contains("i18n/de/"), "{text}");
}

// Both copies of the third-party notices hold licence texts word for word,
// with numbered sections in them: each passes with such a text, and each
// still fails with a private term in it.
#[test]
fn both_notices_files_are_read_for_private_terms_only() {
    for name in ["THIRD-PARTY.md", "THIRD-PARTY-NOTICES"] {
        let tree = Tree::new(name);
        let text = "Distributed under the licence, Section 2 of which applies.\n";
        tree.write(name, text);
        tree.lint().passed();

        tree.write(name, &format!("{text}{TERM}\n"));
        let output = tree.lint();
        assert!(
            !output.status.success(),
            "{name} passed with a private term"
        );
        assert!(output.text().contains(name), "{}", output.text());
    }
}

// The same field name outside tests/data, in a doc file, is read as prose
// and fails, naming the line, so the exception covers the recorded answers
// only.
#[test]
fn the_same_word_in_a_doc_fails() {
    let tree = Tree::new("doc");
    tree.write(
        "docs/notes.md",
        &format!("The {} field holds the state.\n", admin_field()),
    );
    let output = tree.lint();
    assert!(!output.status.success(), "{}", output.text());
    let text = output.text();
    assert!(text.contains("docs/notes.md:1"), "{text}");
}

// A comment in the code that holds an internal name fails, naming the line.
#[test]
fn a_comment_with_an_internal_name_fails() {
    let tree = Tree::new("comment");
    tree.write("src/main.rs", "fn main() {}\n");
    tree.lint().passed();

    let internal = internal_name();
    tree.write(
        "src/main.rs",
        &format!("// Written for {internal}.\nfn main() {{}}\n"),
    );
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    assert!(text.contains("src/main.rs:1"), "{text}");
}

// A file with a NUL byte, such as a picture, is no text: an internal name
// among its bytes passes, while the same bytes without the NUL fail, naming
// the file. A private term in the path of such a file still fails.
#[test]
fn a_file_with_a_nul_byte_is_checked_by_its_path_only() {
    let tree = Tree::new("binary");
    let internal = internal_name();
    tree.write("docs/picture.png", &format!("\u{89}PNG\0 {internal} \n"));
    tree.lint().passed();

    tree.write("docs/picture.png", &format!("PNG {internal} \n"));
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    assert!(text.contains("docs/picture.png:1"), "{text}");

    std::fs::remove_file(tree.root.join("docs/picture.png")).unwrap();
    tree.write(&format!("docs/{TERM}.png"), "\u{89}PNG\0\n");
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    assert!(text.contains("private term in the path"), "{text}");
}

// A README line that names the folder of the translated catalogs passes,
// although the folder's name has the shape of an internal name; a real one
// on the next line still fails, naming that line.
#[test]
fn the_catalog_folder_in_a_doc_passes() {
    let tree = Tree::new("catalog-folder");
    let line = "Each language is the file `i18n/<tag>/sundog.ftl`.\n";
    tree.write("README.md", line);
    tree.lint().passed();

    let internal = internal_name();
    tree.write("README.md", &format!("{line}Written for {internal}.\n"));
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    assert!(text.contains("README.md:2"), "{text}");
}

/// A test file of the made-up tree: one test whose name starts with
/// `prefix` and that holds the string `note`.
fn test_file(prefix: &str, note: &str) -> String {
    format!("#[test]\nfn {prefix}reads_the_file() {{\n    let note = \"{note}\";\n}}\n")
}

// Test files are read for two kinds of ID that only the project's own
// records explain: the ID that ties a test to what it proves, in the name
// of a test, and the ID of one of those records, in a string. Both are put
// together at run time, so that this file itself holds neither. A test file
// with neither passes; each ID fails, naming its line and the ID. The line
// of the pattern file that allows record IDs in test strings lets the
// string pass, while the name still fails.
#[test]
fn ids_in_test_names_and_test_strings_fail() {
    let tree = Tree::new("test-ids");
    let file = "tests/reads.rs";
    let control = format!("c_{}_{}", "lint", 1);
    let record = format!("{}-{}", "R", 12);
    tree.write(file, &test_file("", "plain words"));
    tree.lint().passed();

    tree.write(file, &test_file(&format!("{control}_"), "plain words"));
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    let refused_name = format!("{file}:2: control ID in a test name: {control}");
    assert!(text.contains(&refused_name), "{text}");

    tree.write(file, &test_file("", &format!("see {record}")));
    let output = tree.lint();
    assert!(!output.status.success());
    let text = output.text();
    let refused_string = format!("{file}:3: process ID in a test string: {record}");
    assert!(text.contains(&refused_string), "{text}");

    let patterns = "tools/comment-lint-patterns.txt";
    let allowed = std::fs::read_to_string(product_path(patterns)).unwrap()
        + "allow process IDs in test strings\n";
    tree.write(patterns, &allowed);
    tree.lint().passed();
    let both = test_file(&format!("{control}_"), &format!("see {record}"));
    tree.write(file, &both);
    let text = tree.lint().text();
    assert!(text.contains(&refused_name), "{text}");
    assert!(!text.contains(&refused_string), "{text}");
}
