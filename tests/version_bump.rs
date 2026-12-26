//! Tests of `tools/version-bump.py`, which `make version-bump` runs to set
//! the version before a release. Each test copies Cargo.toml, Cargo.lock,
//! VERSION and the metainfo file of this tree into a folder under `target/`
//! and runs the tool on the copy, so the tree itself is never changed.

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

use cargo_files::{own_lock_version, table, toml_string};
use command::{Run, run};
use common::{ROOT, product_path};
use make::make;
use read::read;
use scratch::{scratch, write};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const METAINFO: &str = "data/io.github.elalonde.sundog.metainfo.xml";
const FILES: [&str; 4] = ["Cargo.toml", "Cargo.lock", "VERSION", METAINFO];

struct Copy {
    folder: PathBuf,
}

impl Copy {
    fn new(test: &str) -> Self {
        let folder = scratch(&format!("version-bump/{test}"));
        for name in FILES {
            write(&folder.join(name), &read(name));
        }
        Copy { folder }
    }

    #[track_caller]
    fn bump(&self, version: &str) -> Run {
        run(Command::new("python3")
            .arg(product_path("tools/version-bump.py"))
            .arg(version)
            .arg("--root")
            .arg(&self.folder))
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.folder.join(name)).unwrap()
    }
}

/// The UTC date of now as `YYYY-MM-DD`, read the same way the tool reads it.
fn utc_date() -> String {
    let printed = run(Command::new("python3").args([
        "-c",
        "import datetime; print(datetime.datetime.now(datetime.timezone.utc).date())",
    ]))
    .passed()
    .stdout;
    printed.trim().to_string()
}

/// The metainfo file of this tree without a releases element, as a version
/// with a label leaves it.
fn metainfo_without_releases() -> String {
    let text = read(METAINFO);
    let Some(start) = text.find("  <releases>\n") else {
        return text;
    };
    let end_tag = "  </releases>\n";
    let end = start + text[start..].find(end_tag).unwrap() + end_tag.len();
    format!("{}{}", &text[..start], &text[end..])
}

/// The metainfo file of a release of `version` on `date`: the file of a
/// development version with one releases element right before the end of
/// the component.
fn metainfo_of_release(version: &str, date: &str) -> String {
    let base = metainfo_without_releases();
    assert!(base.ends_with("\n</component>\n"), "{base}");
    base.replacen(
        "\n</component>\n",
        &format!(
            "\n  <releases>\n    <release version=\"{version}\" date=\"{date}\"/>\n  </releases>\n</component>\n"
        ),
        1,
    )
}

/// Bumps the copy to `version` and returns the metainfo file it expects,
/// with the date of the run; a run that crosses midnight in UTC may write
/// either date, and the one that the file holds is chosen.
#[track_caller]
fn bump_release(copy: &Copy, version: &str) -> String {
    let before = utc_date();
    copy.bump(version).passed();
    let after = utc_date();
    let written = copy.read(METAINFO);
    let date = if written.contains(&format!("date=\"{after}\"")) {
        after
    } else {
        before
    };
    metainfo_of_release(version, &date)
}

/// The version of the [package] table of a Cargo.toml text.
#[track_caller]
fn manifest_version(text: &str) -> String {
    toml_string(table(text, "package"), "version").expect("[package] has no version")
}

/// The lines in which two texts differ, as (old, new) pairs.
fn changed_lines(old: &str, new: &str) -> Vec<(String, String)> {
    assert_eq!(old.lines().count(), new.lines().count(), "lines were added");
    old.lines()
        .zip(new.lines())
        .filter(|(a, b)| a != b)
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

// A bump to 0.1.0 writes the version into VERSION, changes the version line
// of the [package] table and the version line of the applet's own lock
// entry, and changes no other line of either file.
#[test]
fn bump_sets_the_version_in_all_three_files_and_nothing_else() {
    let copy = Copy::new("sets");
    copy.bump("0.1.0").passed();
    assert_eq!(copy.read("VERSION"), "0.1.0\n");
    let old_version = read("VERSION").trim_end().to_string();
    let expected = vec![(
        format!("version = \"{old_version}\""),
        "version = \"0.1.0\"".to_string(),
    )];
    if old_version != "0.1.0" {
        assert_eq!(
            changed_lines(&read("Cargo.toml"), &copy.read("Cargo.toml")),
            expected
        );
        assert_eq!(
            changed_lines(&read("Cargo.lock"), &copy.read("Cargo.lock")),
            expected
        );
    }
    assert_eq!(own_lock_version(&copy.read("Cargo.lock")), "0.1.0");
}

// A second bump to the development version that the files already hold
// changes no byte of them, so a bump run twice leaves nothing to commit.
#[test]
fn bump_to_the_same_version_changes_nothing() {
    let copy = Copy::new("again");
    copy.bump("0.2.0-dev").passed();
    let before: Vec<String> = FILES.iter().map(|name| copy.read(name)).collect();
    copy.bump("0.2.0-dev").passed();
    let after: Vec<String> = FILES.iter().map(|name| copy.read(name)).collect();
    assert_eq!(before, after);
}

// A bump to the release 0.2.0 writes the version into the three version
// files and gives the metainfo file one releases element with that version
// and the UTC date of the run, right before the end of the component, with
// every other line of the file as it was.
#[test]
fn bump_of_a_release_writes_the_releases_element_with_the_date_of_the_run() {
    let copy = Copy::new("release");
    let expected = bump_release(&copy, "0.2.0");
    assert_eq!(copy.read("VERSION"), "0.2.0\n");
    assert_eq!(manifest_version(&copy.read("Cargo.toml")), "0.2.0");
    assert_eq!(own_lock_version(&copy.read("Cargo.lock")), "0.2.0");
    assert_eq!(copy.read(METAINFO), expected);
}

// A second bump of a release replaces the releases element of the first, so
// that the metainfo file still has one element, with the newer version.
#[test]
fn second_bump_of_a_release_replaces_the_releases_element_and_adds_none() {
    let copy = Copy::new("release-again");
    bump_release(&copy, "0.2.0");
    let expected = bump_release(&copy, "0.2.1");
    let metainfo = copy.read(METAINFO);
    assert_eq!(metainfo.matches("<releases>").count(), 1, "{metainfo}");
    assert_eq!(metainfo, expected);
    let expected = bump_release(&copy, "0.2.1");
    assert_eq!(copy.read(METAINFO), expected);
}

// A version with a label is no release: a bump to 0.2.0-dev leaves the
// metainfo file as it is, both the file of a development version and one
// that already has the releases element of an earlier release.
#[test]
fn bump_with_a_label_leaves_the_metainfo_file_as_it_is() {
    let copy = Copy::new("label");
    copy.bump("0.2.0-dev").passed();
    assert_eq!(copy.read("VERSION"), "0.2.0-dev\n");
    assert_eq!(copy.read(METAINFO), read(METAINFO));
    bump_release(&copy, "0.2.0");
    let released = copy.read(METAINFO);
    assert!(copy.bump("0.3.0-dev").status.success());
    assert_eq!(copy.read("VERSION"), "0.3.0-dev\n");
    assert_eq!(copy.read(METAINFO), released);
}

// A metainfo file whose component has no end, or that has two releases
// elements, is refused for a release before any file is written, so the
// version files do not move ahead of the metainfo file.
#[test]
fn bump_changes_no_file_when_the_metainfo_file_cannot_be_changed() {
    let doubled = metainfo_of_release("0.1.0", "2026-01-01").replacen(
        "\n</component>\n",
        "\n  <releases>\n  </releases>\n</component>\n",
        1,
    );
    let broken = read(METAINFO).replace("</component>", "");
    for (case, metainfo) in [("no-end", broken), ("doubled", doubled)] {
        let copy = Copy::new(&format!("metainfo-{case}"));
        write(&copy.folder.join(METAINFO), &metainfo);
        let output = copy.bump("0.3.0");
        assert!(!output.status.success(), "{case} passed");
        assert!(
            output.stderr.contains("metainfo"),
            "{case}: {}",
            output.stderr
        );
        for name in ["Cargo.toml", "Cargo.lock", "VERSION"] {
            assert_eq!(copy.read(name), read(name), "{case} changed {name}");
        }
        assert_eq!(
            copy.read(METAINFO),
            metainfo,
            "{case} changed the metainfo file"
        );
    }
}

// Until its release the line holds its development version in Cargo.toml,
// Cargo.lock and VERSION: the version of the coming release with the label
// `dev`, such as 1.2.0-dev. After the bump of the release it holds a
// version with no label.
#[test]
fn the_tree_holds_the_development_version_until_the_release() {
    let version = read("VERSION").trim_end().to_string();
    if let Some((_, label)) = version.split_once('-') {
        assert_eq!(label, "dev", "{version} has a label other than dev");
    }
    assert_eq!(manifest_version(&read("Cargo.toml")), version);
    assert_eq!(own_lock_version(&read("Cargo.lock")), version);
}

// A version that is not three numbers with an optional label, or no
// version at all, fails with a line that names the form, and every file
// stays as it was.
#[test]
fn bump_refuses_a_version_of_another_form_and_changes_no_file() {
    let copy = Copy::new("refuses");
    for version in ["", "0.1", "v0.1.0", "0.1.0.1", "0.1.0-", "0.1.0 ", "1.x.0"] {
        let output = copy.bump(version);
        assert!(!output.status.success(), "{version:?} passed");
        assert!(
            output.stderr.contains("is not a version"),
            "{version:?}: {}",
            output.stderr
        );
        for name in FILES {
            assert_eq!(copy.read(name), read(name), "{version:?} changed {name}");
        }
    }
}

// A lock with no entry of the applet's own is refused before any file is
// written, so Cargo.toml and VERSION do not move ahead of the lock.
#[test]
fn bump_changes_no_file_when_the_lock_has_no_own_entry() {
    let copy = Copy::new("no-entry");
    let lock = copy.read("Cargo.lock").replace(
        "name = \"cosmic-ext-applet-sundog\"",
        "name = \"another-name\"",
    );
    write(&copy.folder.join("Cargo.lock"), &lock);
    let output = copy.bump("0.3.0");
    assert!(!output.status.success());
    assert!(output.stderr.contains("Cargo.lock"));
    assert_eq!(copy.read("Cargo.toml"), read("Cargo.toml"));
    assert_eq!(copy.read("VERSION"), read("VERSION"));
    assert_eq!(copy.read(METAINFO), read(METAINFO));
    assert_eq!(copy.read("Cargo.lock"), lock);
}

// A file that cannot be written, here VERSION made a folder, stops the bump
// with a line that names it and the two files already written before it,
// in place of a traceback, and the metainfo file after it stays as it was.
#[test]
fn a_failed_write_names_the_files_written_before_it() {
    let copy = Copy::new("failed-write");
    fs::remove_file(copy.folder.join("VERSION")).unwrap();
    fs::create_dir(copy.folder.join("VERSION")).unwrap();
    let output = copy.bump("0.3.0");
    assert!(!output.status.success());
    let line = output
        .stderr
        .lines()
        .find(|line| line.starts_with("version-bump: cannot write VERSION: "))
        .unwrap_or_else(|| panic!("{}", output.stderr));
    assert!(
        line.ends_with("; written before it: Cargo.toml, Cargo.lock"),
        "{line}"
    );
    assert!(!output.stderr.contains("Traceback"), "{}", output.stderr);
    assert_eq!(copy.read(METAINFO), read(METAINFO));
}

// make version-bump hands the VERSION variable to the tool as the version
// to set.
#[test]
fn make_version_bump_runs_the_tool_with_the_variable() {
    let text = run(make(Path::new(ROOT)).args(["--dry-run", "version-bump", "VERSION=0.4.0"]))
        .passed()
        .stdout;
    assert!(
        text.lines()
            .any(|line| line.trim() == "python3 tools/version-bump.py \"0.4.0\""),
        "{text}"
    );
}
