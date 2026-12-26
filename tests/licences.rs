//! Tests of the licence tool, `tools/licences.py`, which the `licences`
//! stage of `make check` runs. Each test writes a small made-up dependency
//! graph, in the forms of `cargo metadata` and of `cargo tree`, into a folder
//! under `target/`, with a folder for each package that holds its licence
//! files, and runs the tool on it.

#[path = "common/command.rs"]
mod command;
mod common;
#[path = "common/scratch.rs"]
mod scratch;

use command::{Run, run};
use common::product_path;
use scratch::{scratch, write};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The legal code of CC BY 4.0, the licence of the weather data that the
/// notices credit, as the product keeps it for the tool to copy.
const LEGAL_CODE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tools/licence-texts/CC-BY-4.0.txt"
);

/// One package of a made-up graph.
struct Package {
    name: &'static str,
    licence: Option<&'static str>,
    /// Licence files in the package's root, as (file name, text).
    files: &'static [(&'static str, &'static str)],
    /// The kind of the dependency from the root: "normal", "build" or "dev".
    /// cargo tree lists the first two only.
    kind: &'static str,
    /// The source as cargo metadata writes it, and as cargo tree writes it
    /// (None for crates.io).
    source: &'static str,
    tree_source: Option<&'static str>,
    /// The package's folder, under the graph's folder.
    folder: Option<&'static str>,
}

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

const fn package(name: &'static str, licence: &'static str) -> Package {
    Package {
        name,
        licence: Some(licence),
        files: &[("LICENSE", "Some licence text.")],
        kind: "normal",
        source: CRATES_IO,
        tree_source: None,
        folder: None,
    }
}

struct Graph {
    folder: PathBuf,
}

impl Graph {
    /// Write the graph of `packages`, all direct dependencies of the root,
    /// and the rows of the licence-files table, into a new folder.
    fn new(test: &str, packages: &[Package], rows: &str) -> Self {
        let folder = scratch(&format!("licences/{test}"));
        let mut entries = vec![format!(
            r#"{{"id":"root","name":"root","version":"1.0.0","license":"MIT","license_file":null,"source":null,"manifest_path":{}}}"#,
            json_string(&folder.join("root/Cargo.toml"))
        )];
        let mut deps = Vec::new();
        let mut tree = vec![format!("root v1.0.0 ({})", folder.join("root").display())];
        for package in packages {
            let root = folder.join(package.folder.unwrap_or(package.name));
            fs::create_dir_all(&root).unwrap();
            for (file, text) in package.files {
                write(&root.join(file), text);
            }
            let licence = package
                .licence
                .map_or("null".to_string(), |text| format!("{text:?}"));
            entries.push(format!(
                r#"{{"id":"{name}","name":"{name}","version":"1.0.0","license":{licence},"license_file":null,"source":"{source}","manifest_path":{path}}}"#,
                name = package.name,
                source = package.source,
                path = json_string(&root.join("Cargo.toml")),
            ));
            if package.kind != "dev" {
                let source = package
                    .tree_source
                    .map_or(String::new(), |source| format!(" ({source})"));
                tree.push(format!("{} v1.0.0{source}", package.name));
            }
            let kind = match package.kind {
                "normal" => "null".to_string(),
                other => format!("{other:?}"),
            };
            deps.push(format!(
                r#"{{"name":"{name}","pkg":"{name}","dep_kinds":[{{"kind":{kind},"target":null}}]}}"#,
                name = package.name
            ));
        }
        let mut nodes = vec![format!(r#"{{"id":"root","deps":[{}]}}"#, deps.join(","))];
        for package in packages {
            nodes.push(format!(r#"{{"id":"{}","deps":[]}}"#, package.name));
        }
        let metadata = format!(
            r#"{{"packages":[{}],"resolve":{{"root":"root","nodes":[{}]}}}}"#,
            entries.join(","),
            nodes.join(",")
        );
        write(&folder.join("metadata.json"), &metadata);
        write(&folder.join("tree.txt"), &(tree.join("\n") + "\n"));
        write(
            &folder.join("licence-files.tsv"),
            &format!("package\tlicence\tlicence file\n{rows}"),
        );
        Graph { folder }
    }

    #[track_caller]
    fn run(&self, write: bool) -> Run {
        self.run_with_legal_code(write, Path::new(LEGAL_CODE))
    }

    /// Run the tool with `legal_code` in place of the legal code of CC BY 4.0
    /// that the product keeps.
    #[track_caller]
    fn run_with_legal_code(&self, write: bool, legal_code: &Path) -> Run {
        let mut command = Command::new("python3");
        command.arg(product_path("tools/licences.py"));
        if write {
            command.arg("--write");
        }
        command.arg("--legal-code").arg(legal_code);
        command
            .arg("--metadata")
            .arg(self.folder.join("metadata.json"))
            .arg("--tree")
            .arg(self.folder.join("tree.txt"))
            .arg("--licence-files")
            .arg(self.folder.join("licence-files.tsv"))
            .arg("--output")
            .arg(self.output());
        run(&mut command)
    }

    fn output(&self) -> PathBuf {
        self.folder.join("THIRD-PARTY.md")
    }

    /// The text of the notices file that the tool wrote or checked.
    #[track_caller]
    fn notices(&self) -> String {
        fs::read_to_string(self.output()).unwrap()
    }
}

fn json_string(path: &Path) -> String {
    format!("{:?}", path.to_str().unwrap())
}

// A package under the GPL fails the check, and the failure line names the
// package, its version and the refused licence.
#[test]
fn refused_licence_fails_and_names_the_package() {
    let graph = Graph::new(
        "refused",
        &[package("fine", "MIT"), package("copyleft", "GPL-3.0-only")],
        "",
    );
    let output = graph.run(true);
    assert!(!output.status.success());
    let errors = output.stderr;
    assert!(errors.contains("copyleft 1.0.0"), "{errors}");
    assert!(errors.contains("GPL-3.0-only"), "{errors}");
    assert!(!errors.contains("fine 1.0.0"), "{errors}");
}

// Every member of the three refused families is refused, with any version,
// suffix or exception.
#[test]
fn every_gpl_family_form_is_refused() {
    for licence in [
        "GPL-2.0",
        "GPL-2.0+",
        "GPL-3.0-or-later",
        "LGPL-2.1-only",
        "AGPL-3.0-only",
        "GPL-2.0-only WITH Classpath-exception-2.0",
    ] {
        let graph = Graph::new("families", &[package("copyleft", licence)], "");
        let output = graph.run(true);
        assert!(!output.status.success(), "{licence} passes");
        assert!(output.stderr.contains("refused"), "{licence}");
    }
}

// An ID on neither list fails, named in the failure line, so that a person
// decides about it before it ships.
#[test]
fn licence_on_neither_list_fails_and_is_named() {
    let graph = Graph::new("unknown", &[package("odd", "Odd-License-1.0")], "");
    let output = graph.run(true);
    assert!(!output.status.success());
    let errors = output.stderr;
    assert!(errors.contains("odd 1.0.0"), "{errors}");
    assert!(
        errors.contains("on neither list: Odd-License-1.0"),
        "{errors}"
    );
}

// Public-domain and file-level copyleft licences pass, as do expressions
// where one alternative is made of allowed IDs only.
#[test]
fn allowed_licences_and_expressions_pass() {
    let graph = Graph::new(
        "allowed",
        &[
            package("public", "CC0-1.0"),
            package("filelevel", "MPL-2.0"),
            package("either", "MIT OR GPL-3.0-only"),
            package("lesser", "MIT OR LGPL-3.0-or-later"),
            package("slash", "MIT/Apache-2.0"),
            package("both", "(MIT OR Apache-2.0) AND Unicode-3.0"),
            package("llvm", "Apache-2.0 WITH LLVM-exception"),
        ],
        "",
    );
    graph.run(true).passed();
    // The check of the file it just wrote passes too.
    graph.run(false).passed();
}

// An alternative passes only when every one of its IDs is allowed, so an
// AND with a refused licence fails, naming the package and the refused ID.
#[test]
fn and_with_a_refused_licence_fails() {
    let graph = Graph::new("and", &[package("mixed", "MIT AND LGPL-3.0-only")], "");
    let output = graph.run(true);
    assert!(!output.status.success());
    let errors = output.stderr;
    assert!(errors.contains("mixed 1.0.0"), "{errors}");
    assert!(errors.contains("refused: LGPL-3.0-only"), "{errors}");
}

// A committed file that is not the tool's output fails the check, and
// writing it again makes the check pass.
#[test]
fn stale_third_party_file_fails_the_check() {
    let graph = Graph::new("stale", &[package("fine", "MIT")], "");
    graph.run(true).passed();
    let text = graph.notices();
    fs::write(graph.output(), text.replace("fine", "other")).unwrap();
    let output = graph.run(false);
    assert!(!output.status.success());
    assert!(output.stderr.contains("THIRD-PARTY.md"));
    graph.run(true).passed();
    graph.run(false).passed();
}

// A missing file fails the check as a stale one does.
#[test]
fn missing_third_party_file_fails_the_check() {
    let graph = Graph::new("missing", &[package("fine", "MIT")], "");
    let output = graph.run(false);
    assert!(!output.status.success());
    assert!(output.stderr.contains("THIRD-PARTY.md"));
}

// The tool writes the same text as THIRD-PARTY-NOTICES beside the first
// file. A second copy that differs, or is missing, fails the check and is
// named, even while THIRD-PARTY.md itself is current.
#[test]
fn notices_copy_has_the_same_text_and_is_checked() {
    let graph = Graph::new("notices", &[package("fine", "MIT")], "");
    graph.run(true).passed();
    let copy = graph.folder.join("THIRD-PARTY-NOTICES");
    assert_eq!(fs::read_to_string(&copy).unwrap(), graph.notices());
    let text = fs::read_to_string(&copy).unwrap();
    fs::write(&copy, text.replace("fine", "other")).unwrap();
    let output = graph.run(false);
    assert!(!output.status.success());
    assert!(
        output.stderr.contains("THIRD-PARTY-NOTICES"),
        "{}",
        output.stderr
    );
    assert!(
        !output.stderr.contains("THIRD-PARTY.md"),
        "{}",
        output.stderr
    );
    fs::remove_file(&copy).unwrap();
    let output = graph.run(false);
    assert!(!output.status.success());
    assert!(
        output.stderr.contains("THIRD-PARTY-NOTICES"),
        "{}",
        output.stderr
    );
    graph.run(true).passed();
    graph.run(false).passed();
}

/// The data section that both notices files end with, before the legal
/// code: the credit of each source of weather and place data, word for
/// word as the notices must give it.
const DATA_SECTION: &str = "\n## Data

The forecast of a place whose source is Open-Meteo is weather data by
Open-Meteo.com (https://open-meteo.com/), licensed under CC BY 4.0
(https://creativecommons.org/licenses/by/4.0/). Sundog converts the
units of the values and rounds them. The models and national weather
services that Open-Meteo draws on are listed at
https://open-meteo.com/en/licence.

The place search uses the Open-Meteo geocoding API, with location data
from GeoNames (https://www.geonames.org/), licensed under CC BY 4.0.

The forecast and the alerts of a place whose source is US NWS are data
from the U.S. National Weather Service (https://www.weather.gov/).

The text of the licence CC BY 4.0 follows.

";

fn sha256(path: &Path) -> String {
    let printed = run(Command::new("python3")
        .arg("-c")
        .arg("import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest())")
        .arg(path))
    .passed()
    .stdout;
    printed.trim().to_string()
}

// The legal code that the product keeps is the plain text that Creative
// Commons publishes: 18657 bytes in 396 lines with LF ends and no CR, from
// its title to its closing line and the empty line after it, with the
// published SHA-256.
#[test]
fn kept_legal_code_is_the_published_text() {
    let bytes = fs::read(LEGAL_CODE).unwrap();
    assert_eq!(bytes.len(), 18657);
    assert!(!bytes.contains(&b'\r'));
    assert_eq!(bytes.iter().filter(|&&byte| byte == b'\n').count(), 396);
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.starts_with("Attribution 4.0 International\n"));
    assert!(text.ends_with('\n'));
    assert!(
        text.trim_end()
            .ends_with("\nCreative Commons may be contacted at creativecommons.org.")
    );
    assert_eq!(
        sha256(Path::new(LEGAL_CODE)),
        "9ba9550ad48438d0836ddab3da480b3b69ffa0aac7b7878b5a0039e7ab429411"
    );
}

// Both notices files end, after the packages, with the data section word
// for word and then the kept legal code byte for byte, with nothing after
// it.
#[test]
fn notices_end_with_the_data_credit_and_the_legal_code() {
    let graph = Graph::new("data", &[package("fine", "MIT")], "");
    graph.run(true).passed();
    let mut ending = DATA_SECTION.as_bytes().to_vec();
    ending.extend(fs::read(LEGAL_CODE).unwrap());
    for name in ["THIRD-PARTY.md", "THIRD-PARTY-NOTICES"] {
        let written = fs::read(graph.folder.join(name)).unwrap();
        assert!(
            written.ends_with(&ending),
            "{name} does not end with the data section and the legal code"
        );
        let text = String::from_utf8(written).unwrap();
        let data = text.find("\n## Data\n").unwrap();
        assert!(text.find("## Licence texts").unwrap() < data, "{text}");
        assert_eq!(text.matches("\n## Data\n").count(), 1);
    }
}

// A notices file whose data section was cut off, or whose lines end in CR
// LF, is not the tool's output: the check fails and names the file, and
// writing again makes it pass.
#[test]
fn notices_without_the_data_section_fail_the_check() {
    let graph = Graph::new("no-data", &[package("fine", "MIT")], "");
    graph.run(true).passed();
    let written = graph.notices();
    let cut = &written[..written.find("\n## Data\n").unwrap() + 1];
    for (name, changed) in [
        ("THIRD-PARTY.md", cut.to_string()),
        ("THIRD-PARTY-NOTICES", cut.to_string()),
        ("THIRD-PARTY.md", written.replace('\n', "\r\n")),
    ] {
        fs::write(graph.folder.join(name), changed).unwrap();
        let output = graph.run(false);
        assert!(!output.status.success(), "{name} passes changed");
        assert!(output.stderr.contains(name), "{}", output.stderr);
        graph.run(true).passed();
        graph.run(false).passed();
    }
}

// A copy of the legal code that was cut short, saved with CR LF line ends,
// or changed in one byte is refused by its size or digest, both when the
// notices are written and when they are checked; the check also names the
// notices that such a copy would put out of date.
#[test]
fn a_changed_legal_code_fails_the_check() {
    let graph = Graph::new("legal-code", &[package("fine", "MIT")], "");
    graph.run(true).passed();
    let original = fs::read_to_string(LEGAL_CODE).unwrap();
    let one_byte = original.replacen("Attribution 4.0", "Attribution 4.1", 1);
    assert_eq!(one_byte.len(), original.len());
    let cases = [
        ("cut short", original[..original.len() / 2].to_string()),
        ("CR line ends", original.replace('\n', "\r\n")),
        ("one byte changed", one_byte),
    ];
    for (case, text) in cases {
        let copy = graph.folder.join("CC-BY-4.0.txt");
        fs::write(&copy, text).unwrap();
        let checked = graph.run_with_legal_code(false, &copy);
        assert!(!checked.status.success(), "a legal code {case} passes");
        let problems = checked.stderr;
        assert!(
            problems.contains("CC-BY-4.0.txt is ") && problems.contains("SHA-256"),
            "{case}: {problems}"
        );
        assert!(problems.contains("THIRD-PARTY.md"), "{case}: {problems}");
        let written = graph.run_with_legal_code(true, &copy);
        assert!(!written.status.success(), "a legal code {case} is written");
        assert!(
            written.stderr.contains("CC-BY-4.0.txt is "),
            "{case}: {}",
            written.stderr
        );
        graph.run(true).passed();
    }
    graph.run(false).passed();
}

// The file lists each package with its version, licence and source, and
// writes a licence text that two packages share only once, under both
// names.
#[test]
fn third_party_file_lists_packages_and_shares_texts() {
    let shared: &[(&str, &str)] = &[("LICENSE-MIT", "Same words.")];
    let graph = Graph::new(
        "shared",
        &[
            Package {
                files: shared,
                ..package("one", "MIT")
            },
            Package {
                files: &[("LICENSE", "Same   words.\n"), ("COPYING", "Other.")],
                ..package("two", "MIT")
            },
        ],
        "",
    );
    graph.run(true).passed();
    let text = graph.notices();
    assert!(text.contains("| one | 1.0.0 | MIT | crates.io |"), "{text}");
    assert!(text.contains("| two | 1.0.0 | MIT | crates.io |"), "{text}");
    assert_eq!(text.matches("Same").count(), 1, "{text}");
    assert!(text.contains("Used by: one 1.0.0, two 1.0.0."), "{text}");
    assert!(text.contains("Other."), "{text}");
}

// A package with no licence field fails unless a row of the licence-files
// table gives its licence and file; with the row it passes, and the file of
// the row, even outside the package's root, is in the output.
#[test]
fn package_without_licence_needs_a_row() {
    let bare = || Package {
        licence: None,
        files: &[],
        ..package("bare", "MIT")
    };
    let graph = Graph::new("no-row", &[bare()], "");
    let output = graph.run(true);
    assert!(!output.status.success());
    assert!(output.stderr.contains("bare 1.0.0"));

    let graph = Graph::new("row", &[bare()], "bare\tMPL-2.0\t../repo-licence.txt\n");
    fs::write(graph.folder.join("repo-licence.txt"), "Repository licence.").unwrap();
    graph.run(true).passed();
    let text = graph.notices();
    assert!(text.contains("| bare | 1.0.0 | MPL-2.0 |"), "{text}");
    assert!(text.contains("Repository licence."), "{text}");
}

// A row of the licence-files table that no shipped package needs fails the
// tool and is named: one for a package that is not in the graph, and one
// for a package that has a licence field of its own.
#[test]
fn a_row_that_no_package_needs_fails() {
    let rows = "gone\tMIT\t../LICENSE\nfine\tMIT\t../LICENSE\n";
    let graph = Graph::new("unneeded-row", &[package("fine", "MIT")], rows);
    let output = graph.run(true);
    assert!(!output.status.success());
    let errors = output.stderr;
    assert!(
        errors.contains("the row gone names no shipped package"),
        "{errors}"
    );
    assert!(
        errors.contains("the row fine names no shipped package"),
        "{errors}"
    );
}

// A package that cargo metadata lists but cargo tree does not, such as a dev
// dependency or an optional one of a feature that is off, never reaches the
// binary: its licence is not judged and it is not listed.
#[test]
fn packages_outside_cargo_tree_are_not_checked() {
    let graph = Graph::new(
        "outside-tree",
        &[
            package("fine", "MIT"),
            Package {
                kind: "dev",
                ..package("testonly", "GPL-3.0-only")
            },
        ],
        "",
    );
    graph.run(true).passed();
    let text = graph.notices();
    assert!(!text.contains("testonly"));
}

const LIBCOSMIC_GIT: &str =
    "git+https://github.com/pop-os/libcosmic?rev=dd108aa#dd108aa99d7306110eef06da43eafc109e1ab151";
const LIBCOSMIC_TREE: &str = "https://github.com/pop-os/libcosmic?rev=dd108aa#dd108aa9";

// A git package with no licence file in its own folder takes the licence
// files of the top of its git checkout, the nearest folder upward that holds
// Cargo's file `.cargo-ok`; cargo tree's marks after the source are read.
#[test]
fn git_package_gets_the_licence_of_its_checkout() {
    let graph = Graph::new(
        "checkout",
        &[Package {
            files: &[],
            source: LIBCOSMIC_GIT,
            tree_source: Some(LIBCOSMIC_TREE),
            folder: Some("checkout/crates/inner"),
            ..package("inner", "MIT")
        }],
        "",
    );
    let checkout = graph.folder.join("checkout");
    fs::write(checkout.join(".cargo-ok"), "").unwrap();
    fs::write(checkout.join("LICENSE-MIT"), "Checkout licence.").unwrap();
    let tree = fs::read_to_string(graph.folder.join("tree.txt")).unwrap();
    fs::write(
        graph.folder.join("tree.txt"),
        tree.replace("inner v1.0.0 (", "inner v1.0.0 (proc-macro) (")
            + &format!("inner v1.0.0 ({LIBCOSMIC_TREE}) (*)\n"),
    )
    .unwrap();
    graph.run(true).passed();
    let text = graph.notices();
    assert!(text.contains("Checkout licence."), "{text}");
    assert!(!text.contains("Packages with no licence file"), "{text}");
}

// In the source archive the crates are vendored, and a crate's licence file
// at the top of its repository is gone. The notices are written in a clone,
// where that file is there; then the package's folder is made into a vendored
// copy, with the checksum file of cargo vendor and without the repository's
// licence. The check still passes, with the text taken from the committed
// notices, and the file it would write is unchanged. When the committed file
// gives that text to another package only, the check fails and names the
// package.
#[test]
fn vendored_package_takes_its_outside_licence_from_the_committed_notices() {
    let graph = Graph::new(
        "vendored",
        &[
            Package {
                licence: None,
                files: &[],
                source: LIBCOSMIC_GIT,
                tree_source: Some(LIBCOSMIC_TREE),
                folder: Some("repo/inner"),
                ..package("inner", "MPL-2.0")
            },
            package("plain", "MIT"),
        ],
        "inner\tMPL-2.0\t../LICENSE\n",
    );
    let repository = graph.folder.join("repo");
    fs::write(repository.join("LICENSE"), "Repository licence.").unwrap();
    graph.run(true).passed();
    let written = graph.notices();
    assert!(written.contains("Repository licence."), "{written}");

    fs::remove_file(repository.join("LICENSE")).unwrap();
    fs::write(repository.join("inner/.cargo-checksum.json"), "{}").unwrap();
    graph.run(false).passed();
    assert_eq!(graph.notices(), written);

    for name in ["THIRD-PARTY.md", "THIRD-PARTY-NOTICES"] {
        let path = graph.folder.join(name);
        fs::write(
            &path,
            written.replace("Used by: inner 1.0.0.", "Used by: another 1.0.0."),
        )
        .unwrap();
    }
    let output = graph.run(false);
    assert!(!output.status.success());
    assert!(
        output
            .stderr
            .contains("inner 1.0.0: its licence file is outside"),
        "{}",
        output.stderr
    );
}

// The panel's configuration crates, which libcosmic's applet feature brings
// in from the panel's own repository, have no licence field, and the licence
// file at the top of that repository is the GPL: the check fails and names
// the crate. These are the names and sources that cargo tree lists when the
// feature is on.
#[test]
fn panel_crates_of_the_applet_feature_fail_and_are_named() {
    let panel_git =
        "git+https://github.com/pop-os/cosmic-panel#45340f50c8d59135646340f77566390832e8197e";
    let panel_tree = "https://github.com/pop-os/cosmic-panel#45340f50";
    let graph = Graph::new(
        "applet-feature",
        &[
            Package {
                licence: None,
                source: LIBCOSMIC_GIT,
                tree_source: Some(LIBCOSMIC_TREE),
                ..package("libcosmic", "MPL-2.0")
            },
            Package {
                licence: None,
                files: &[],
                source: panel_git,
                tree_source: Some(panel_tree),
                folder: Some("cosmic-panel/cosmic-panel-config"),
                ..package("cosmic-panel-config", "MIT")
            },
        ],
        "libcosmic\tMPL-2.0\tLICENSE\n",
    );
    fs::write(graph.folder.join("cosmic-panel/.cargo-ok"), "").unwrap();
    fs::write(
        graph.folder.join("cosmic-panel/LICENSE"),
        "GNU GENERAL PUBLIC LICENSE Version 3",
    )
    .unwrap();
    let output = graph.run(true);
    assert!(!output.status.success());
    let errors = output.stderr;
    assert!(errors.contains("cosmic-panel-config 1.0.0"), "{errors}");
    assert!(!errors.contains("libcosmic"), "{errors}");
}
