//! Checks of the build setup: the package, the libcosmic pin, the toolchain,
//! the versions and features of the crates with TLS on ring, the third-party
//! notices, the desktop entry, the metainfo file, the stages of `make check`
//! and the other make targets, the release files, the pictures of the
//! README, the CI workflow that runs the checks, the fonts of the tests, the
//! release profile, the cache folder of the build tools, and that no test
//! skips itself by the account that runs it. A wrong value in any of these
//! builds fine on one machine and breaks the panel or a clean clone on
//! another, so the tests pin each one. The last tests check that the notes
//! on the origin of the test data are words that a reader of the public tree
//! understands.

#[path = "common/cargo_files.rs"]
mod cargo_files;
#[path = "common/command.rs"]
mod command;
mod common;
#[path = "common/flatpak.rs"]
mod flatpak;
#[path = "common/make.rs"]
mod make;
#[path = "common/read.rs"]
mod read;
#[path = "common/scratch.rs"]
mod scratch;
#[path = "common/walk.rs"]
mod walk;

use cargo_files::{dependency, lock_packages, lock_versions, own_lock_version, table, toml_string};
use command::{Run, run};
use common::{ROOT, product_path};
use flatpak::{MANIFEST, manifest, manifest_text};
use make::make;
use read::read;
use scratch::{scratch, write};
use std::path::{Path, PathBuf};
use std::process::Command;
use walk::files_under;

const LIBCOSMIC_COMMIT: &str = "3479b2fdd44c91d573628afd28888beefbb62ddc";
/// The Rust version of the Flatpak SDK's compiler. The toolchain file, the
/// package and the Makefile must all name it, since cargo refuses a crate
/// that needs a newer compiler than the one that builds the bundle.
const RUST_VERSION: &str = "1.98.1";
/// The CI workflow, which several tests read.
const WORKFLOW: &str = ".github/workflows/ci.yml";

// The package has its name, edition and licence and the Rust version that
// cargo resolves against, and it builds one binary, under the name that the
// panel and the bundle start.
#[test]
fn package_has_its_name_edition_licence_and_rust_version() {
    let manifest = read("Cargo.toml");
    assert_eq!(
        toml_string(&manifest, "name").as_deref(),
        Some("cosmic-ext-applet-sundog")
    );
    assert_eq!(toml_string(&manifest, "edition").as_deref(), Some("2024"));
    assert_eq!(toml_string(&manifest, "license").as_deref(), Some("MIT"));
    assert_eq!(
        toml_string(&manifest, "rust-version").as_deref(),
        Some(RUST_VERSION)
    );
    assert_eq!(env!("CARGO_PKG_NAME"), "cosmic-ext-applet-sundog");
    let binaries: Vec<Option<String>> = manifest
        .split("[[bin]]")
        .skip(1)
        .map(|table| toml_string(table, "name"))
        .collect();
    assert_eq!(binaries, [Some("cosmic-ext-applet-sundog".to_string())]);
    assert!(
        Path::new(env!("CARGO_BIN_EXE_cosmic-ext-applet-sundog")).exists(),
        "the binary cosmic-ext-applet-sundog is not built"
    );
}

// The version is written in three places, and release tooling reads VERSION
// while cargo reads the other two: Cargo.toml, the applet's own entry in
// Cargo.lock and VERSION hold the same version, which is also the one the
// build sees.
#[test]
fn version_is_the_same_in_every_place_that_holds_it() {
    let version = read("VERSION");
    assert!(version.ends_with('\n') && version.lines().count() == 1);
    let version = version.trim_end();
    let manifest = read("Cargo.toml");
    assert_eq!(toml_string(&manifest, "version").as_deref(), Some(version));
    assert_eq!(own_lock_version(&read("Cargo.lock")), version);
    assert_eq!(env!("CARGO_PKG_VERSION"), version);
}

// Cargo.lock holds exactly one libcosmic, taken from the pinned commit, and
// every other crate of the libcosmic repository comes from that same commit
// and source; a lock that moved to another commit fails here even when it
// still builds. Two sources of one repository would lock the shared crates
// twice, which cargo then refuses to vendor, so the manifest
// names libcosmic by its plain URL with no rev, and the lock alone pins it.
#[test]
fn lock_pins_libcosmic_to_its_commit() {
    let lock = read("Cargo.lock");
    let packages = lock_packages(&lock, "libcosmic");
    assert_eq!(
        packages.len(),
        1,
        "Cargo.lock has {} libcosmic",
        packages.len()
    );
    let pinned = format!("git+https://github.com/pop-os/libcosmic#{LIBCOSMIC_COMMIT}");
    let source = toml_string(&packages[0], "source").expect("libcosmic has no source");
    assert_eq!(source, pinned);
    let mut from_repository = 0;
    for block in lock.split("[[package]]") {
        let Some(source) = toml_string(block, "source") else {
            continue;
        };
        if source.starts_with("git+https://github.com/pop-os/libcosmic") {
            from_repository += 1;
            assert_eq!(
                source,
                pinned,
                "{} comes from another libcosmic source",
                toml_string(block, "name").unwrap_or_default()
            );
        }
    }
    assert!(from_repository > 1, "no other crate of libcosmic is locked");
    let manifest = read("Cargo.toml");
    let section = table(&manifest, "dependencies.libcosmic");
    assert_eq!(
        toml_string(section, "git").as_deref(),
        Some("https://github.com/pop-os/libcosmic")
    );
    for key in ["rev", "branch", "tag"] {
        assert_eq!(toml_string(section, key), None, "libcosmic names a {key}");
    }
    assert!(section.contains("default-features = false"));
}

// libcosmic is built with exactly the features the applet needs, its
// accessibility feature among them, which hands the names of the buttons
// to a screen reader. The
// feature "applet", and every feature that turns it on, would bring in the
// panel's configuration crates, which are under the GPL; "desktop" would
// bring in another GPL crate of the settings daemon.
#[test]
fn libcosmic_has_exactly_its_features() {
    let manifest = read("Cargo.toml");
    let section = table(&manifest, "dependencies.libcosmic");
    let features = toml_string(section, "features").expect("libcosmic has no features line");
    assert_eq!(
        sorted_names(&features),
        [
            "a11y",
            "autosize",
            "multi-window",
            "tokio",
            "wayland",
            "winit"
        ]
    );
    assert_eq!(
        toml_string(section, "default-features").as_deref(),
        Some("false")
    );
    // The lock agrees: neither of the panel's crates is in it. The settings
    // daemon's crate may stay in the lock as an optional dependency, but no
    // feature that is on builds it, so the licence check does not see it.
    let lock = read("Cargo.lock");
    for crate_name in ["cosmic-panel-config", "xdg-shell-wrapper-config"] {
        assert!(
            lock_packages(&lock, crate_name).is_empty(),
            "Cargo.lock has {crate_name}"
        );
    }
}

// The toolchain file names the Rust version and both components that the
// fmt and clippy stages need, which the minimal profile leaves out. The
// Makefile names the same full version, and its deps stage accepts only a
// rustc of exactly that version, so that 1.98.10 or 1.99 does not pass.
#[test]
fn toolchain_names_its_version_and_components() {
    let toolchain = read("rust-toolchain.toml");
    assert_eq!(
        toml_string(&toolchain, "channel").as_deref(),
        Some(RUST_VERSION)
    );
    let makefile = read("Makefile");
    let setting = makefile
        .lines()
        .find_map(|line| line.strip_prefix("RUST_VERSION :="))
        .expect("the Makefile sets no RUST_VERSION");
    assert_eq!(setting.trim(), RUST_VERSION);
    assert!(
        makefile.contains("rustc --version | grep -q '^rustc $(RUST_VERSION) '"),
        "the deps stage does not check the exact rustc version"
    );
    let components = toml_string(&toolchain, "components").expect("no components line");
    assert_eq!(sorted_names(&components), ["clippy", "rustfmt"]);
}

/// The names of a list of quoted names, such as `["b", "a"]`, sorted.
fn sorted_names(list: &str) -> Vec<String> {
    let mut names: Vec<String> = list
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|name| name.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty())
        .collect();
    names.sort_unstable();
    names
}

/// The value of `key = ...` inside an inline table, up to the next comma or
/// the end of a list. The key must follow a space, so that `features` does
/// not find the end of `default-features`.
fn table_value(table: &str, key: &str) -> Option<String> {
    let start = table.find(&format!(" {key} = "))? + key.len() + 4;
    let rest = &table[start..];
    let end = if rest.starts_with('[') {
        rest.find(']')? + 1
    } else {
        rest.find([',', '}']).unwrap_or(rest.len())
    };
    Some(rest[..end].trim().trim_matches('"').to_string())
}

/// The names in the `features` list of an inline table, sorted.
fn table_features(table: &str) -> Vec<String> {
    sorted_names(&table_value(table, "features").unwrap_or_default())
}

// ashpd and jiff are asked for at the versions written here, without their
// default features and with exactly the features named, and TLS is built
// on ring: ureq has no default features, whose TLS feature would build
// aws-lc-rs and its C library, and asks for no provider of its own, while
// rustls is asked for directly with ring and with none of the features
// that bring aws-lc-rs back.
#[test]
fn crates_ask_for_their_versions_and_tls_on_ring() {
    let manifest = read("Cargo.toml");
    for (name, version, features) in [
        ("ashpd", "0.14", &["open_uri", "tokio"][..]),
        (
            "jiff",
            "1.1",
            &["std", "tz-system", "tzdb-bundle-always"][..],
        ),
    ] {
        let table = dependency(&manifest, name);
        assert_eq!(table_value(&table, "version").as_deref(), Some(version));
        assert_eq!(
            table_value(&table, "default-features").as_deref(),
            Some("false"),
            "{name} keeps its default features"
        );
        assert_eq!(table_features(&table), features, "{name}");
    }

    let ureq = dependency(&manifest, "ureq");
    assert_eq!(
        table_value(&ureq, "default-features").as_deref(),
        Some("false")
    );
    let features = table_features(&ureq);
    assert!(features.iter().any(|name| name == "rustls-no-provider"));
    assert!(
        !features.iter().any(|name| name == "rustls"),
        "ureq turns on its TLS feature with its own provider"
    );

    let rustls = dependency(&manifest, "rustls");
    assert_eq!(table_value(&rustls, "version").as_deref(), Some("0.23"));
    assert_eq!(
        table_value(&rustls, "default-features").as_deref(),
        Some("false"),
        "rustls keeps its default features, which build aws-lc-rs"
    );
    let features = table_features(&rustls);
    assert!(features.iter().any(|name| name == "ring"));
    for refused in ["aws_lc_rs", "aws-lc-rs", "fips"] {
        assert!(
            !features.iter().any(|name| name == refused),
            "rustls has the feature {refused}"
        );
    }
}

// The packages that the binary is built from, as cargo lists them for the
// target of the bundle, hold ring and neither crate of AWS-LC, whose C build
// the bundle's build has never run.
#[test]
fn shipped_tree_holds_ring_and_no_aws_lc() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let tree = run(Command::new(cargo)
        .args([
            "tree",
            "--locked",
            "--offline",
            "--edges",
            "normal,build",
            "--target",
            "x86_64-unknown-linux-gnu",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .current_dir(ROOT))
    .passed();
    let names: Vec<&str> = tree
        .stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(names.contains(&"ring"), "the tree has no ring");
    for refused in ["aws-lc-rs", "aws-lc-sys"] {
        assert!(!names.contains(&refused), "the tree has {refused}");
    }
}

/// The rows of the package table of THIRD-PARTY.md: name, version, licence
/// and source.
fn notice_rows(notices: &str) -> Vec<Vec<&str>> {
    notices
        .split("\n## ")
        .next()
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("| ") && !line.starts_with("| Package |"))
        .filter(|line| !line.starts_with("| ---"))
        .map(|line| {
            line.trim_matches('|')
                .split(" | ")
                .map(str::trim)
                .collect::<Vec<_>>()
        })
        .collect()
}

// The committed notices are those of the current lock: libcosmic at its
// pinned commit, and ring, rustls, ureq and jiff each at its locked version,
// with no crate of AWS-LC and not the settings daemon's crate, which is
// locked but never built. Both copies are the same and end with the credit
// of the weather data and the kept legal code of its licence. Notices left
// from an older lock would name other versions and fail here.
#[test]
fn committed_notices_follow_the_lock_and_end_with_the_data_credit() {
    let notices = read("THIRD-PARTY.md");
    assert!(
        read("THIRD-PARTY-NOTICES") == notices,
        "THIRD-PARTY-NOTICES is not the same as THIRD-PARTY.md"
    );
    let rows = notice_rows(&notices);
    let row = |name: &str| rows.iter().filter(|row| row[0] == name).collect::<Vec<_>>();

    let libcosmic = row("libcosmic");
    assert_eq!(libcosmic.len(), 1);
    assert_eq!(
        libcosmic[0][3],
        format!("https://github.com/pop-os/libcosmic at {LIBCOSMIC_COMMIT}")
    );
    let lock = read("Cargo.lock");
    for name in ["ring", "rustls", "ureq", "jiff"] {
        let mut written: Vec<String> = row(name).iter().map(|row| row[1].to_string()).collect();
        written.sort_unstable();
        let mut locked = lock_versions(&lock, name);
        locked.sort_unstable();
        assert!(!written.is_empty(), "the notices do not name {name}");
        assert!(
            written.iter().all(|version| locked.contains(version)),
            "the notices name {name} {written:?}, the lock {locked:?}"
        );
    }
    let jiff = row("jiff");
    assert!(
        jiff.iter().any(|row| row[1].starts_with("1.")),
        "the notices name no jiff 1"
    );
    for absent in ["aws-lc-rs", "aws-lc-sys", "cosmic-settings-config"] {
        assert!(row(absent).is_empty(), "the notices name {absent}");
    }

    let legal_code = read("tools/licence-texts/CC-BY-4.0.txt");
    assert!(notices.ends_with(&legal_code));
    assert_eq!(notices.matches("\n## Data\n").count(), 1);
    let data = notices.find("\n## Data\n").unwrap();
    assert!(notices.find("\n## Licence texts\n").unwrap() < data);
    let section = &notices[data..notices.len() - legal_code.len()];
    assert!(
        section.contains("Sundog converts the\nunits of the values and rounds them."),
        "{section}"
    );
    assert!(section.ends_with("The text of the licence CC BY 4.0 follows.\n\n"));
}

// The desktop entry holds exactly the keys that make COSMIC Settings list
// the applet under the name Sundog with its own icon, and the panel start
// it, and nothing else, such as the key that would hand the applet the
// host's display. The name is capitalized because a person reads it, while
// `Exec` and `Icon` keep the lower-case binary name and app ID that the
// panel looks up. The word "weather" stays findable by the comment and the
// keywords.
#[test]
fn desktop_entry_has_exactly_its_keys() {
    let entry = read("data/io.github.elalonde.sundog.desktop");
    let mut lines = entry.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(lines.next(), Some("[Desktop Entry]"));
    let mut keys: Vec<&str> = lines.collect();
    keys.sort_unstable();
    let mut expected = vec![
        "Name=Sundog",
        "Comment=Weather and alerts in the panel",
        "Type=Application",
        "Exec=cosmic-ext-applet-sundog",
        "Terminal=false",
        "Categories=COSMIC;",
        "Keywords=COSMIC;Applet;Weather;Forecast;Alerts;",
        "Icon=io.github.elalonde.sundog",
        "NoDisplay=true",
        "X-CosmicApplet=true",
        "X-CosmicShrinkable=true",
        "X-CosmicHoverPopup=Auto",
    ];
    expected.sort_unstable();
    assert_eq!(keys, expected);
}

/// The metainfo file of a version that is still in development. The
/// `provides` element with the COSMIC applet's id is how COSMIC's store
/// tells an applet from an app.
const METAINFO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>io.github.elalonde.sundog</id>
  <metadata_license>MIT</metadata_license>
  <project_license>MIT</project_license>
  <name>Sundog</name>
  <summary>Weather and alerts in the panel</summary>
  <developer id="io.github.elalonde">
    <name>the Sundog authors</name>
  </developer>
  <description>
    <p>Sundog is a weather applet for the COSMIC panel. It shows the current temperature and conditions for the place you choose. Click it to see the next 24 hours, the days ahead and any active weather alerts.</p>
    <p>For places in the United States and its territories, the forecast and alerts come from the US National Weather Service. For places elsewhere, the forecast comes from Open-Meteo, which you can also choose for a US place in the settings. Sundog is not made or endorsed by the National Weather Service or Open-Meteo.</p>
  </description>
  <launchable type="desktop-id">io.github.elalonde.sundog.desktop</launchable>
  <icon type="stock">io.github.elalonde.sundog</icon>
  <categories>
    <category>Utility</category>
  </categories>
  <url type="homepage">https://github.com/elalonde/sundog</url>
  <url type="bugtracker">https://github.com/elalonde/sundog/issues</url>
  <url type="vcs-browser">https://github.com/elalonde/sundog</url>
  <content_rating type="oars-1.1"/>
  <provides>
    <id>com.system76.CosmicApplet</id>
    <binary>cosmic-ext-applet-sundog</binary>
  </provides>
</component>
"#;

/// True when `date` has the form `YYYY-MM-DD`.
fn is_date(date: &str) -> bool {
    let parts: Vec<&str> = date.split('-').collect();
    parts.len() == 3
        && [4, 2, 2]
            .iter()
            .zip(&parts)
            .all(|(len, part)| part.len() == *len && part.bytes().all(|b| b.is_ascii_digit()))
}

// The metainfo file holds exactly the text of a development version while
// VERSION carries a label such as -dev. A release version adds one
// `releases` element with that version and its date before the end of the
// component, and nothing else.
#[test]
fn metainfo_holds_exactly_its_text() {
    let metainfo = read("data/io.github.elalonde.sundog.metainfo.xml");
    let version = read("VERSION").trim().to_string();
    if version.contains('-') {
        assert_eq!(metainfo, METAINFO);
        return;
    }
    let head = METAINFO.strip_suffix("</component>\n").unwrap();
    let rest = metainfo
        .strip_prefix(head)
        .unwrap_or_else(|| panic!("the metainfo file differs before its releases:\n{metainfo}"));
    let opening = format!("  <releases>\n    <release version=\"{version}\" date=\"");
    let date = rest
        .strip_prefix(&opening)
        .and_then(|rest| rest.strip_suffix("\"/>\n  </releases>\n</component>\n"))
        .unwrap_or_else(|| panic!("the releases element of {version} is not as expected:\n{rest}"));
    assert!(is_date(date), "{date}");
}

// The AppStream validator, run with no network, passes the metainfo file
// with no error and no warning. Without its category the validator reports
// an error, and a software centre that lists apps by category would not
// show the applet. The validator must be installed: a test that skipped
// itself when it is missing would let a broken file through on a machine
// without it.
#[test]
fn metainfo_passes_the_appstream_validator() {
    let file = Path::new(ROOT).join("data/io.github.elalonde.sundog.metainfo.xml");
    let output = Command::new("appstreamcli")
        .args(["validate", "--no-net", "--no-color"])
        .arg(&file)
        .output()
        .expect("cannot run appstreamcli; install the package appstream");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "appstreamcli refuses the metainfo file:\n{report}"
    );
    for line in report.lines() {
        assert!(
            !line.starts_with("E:") && !line.starts_with("W:"),
            "appstreamcli reports a problem: {line}"
        );
    }
}

/// The commands that make would run for `targets` in the product's folder. A
/// target that the Makefile lacks fails the test.
#[track_caller]
fn dry_run(targets: &[&str]) -> String {
    run(make(Path::new(ROOT)).arg("--dry-run").args(targets))
        .passed()
        .stdout
}

/// Whether one of the commands that `targets` would run is `command`.
#[track_caller]
fn make_runs(targets: &[&str], command: &str) -> bool {
    dry_run(targets).lines().any(|line| line.trim() == command)
}

// A dry run of `make check` lists the commands of its stages in the order
// they run. Each stage is found by its command, and they must come in
// order, with the proxy variables on the test command so that a live
// request in a test fails.
#[test]
fn make_check_runs_its_stages_in_order_with_the_proxy_for_tests() {
    let text = dry_run(&["check"]);
    let lines: Vec<&str> = text.lines().collect();
    let stages = [
        ("deps", "pkg-config --exists xkbcommon"),
        ("hook", "git config --local core.hooksPath hooks"),
        ("fmt", "cargo fmt --check"),
        (
            "clippy",
            "cargo clippy --locked --all-targets -- -D warnings",
        ),
        ("test", "cargo test --locked"),
        ("licences", "python3 tools/licences.py"),
        ("comment-lint", "tools/comment-lint.sh"),
    ];
    let mut last = None;
    for (stage, command) in stages {
        let place = lines
            .iter()
            .position(|line| line.contains(command))
            .unwrap_or_else(|| panic!("the stage {stage} is not in make check"));
        if let Some((before, at)) = last {
            assert!(place > at, "the stage {stage} runs before {before}");
        }
        last = Some((stage, place));
    }
    let test = lines
        .iter()
        .find(|line| line.contains("cargo test --locked"))
        .unwrap();
    let words: Vec<&str> = test.split_whitespace().collect();
    for variable in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        let setting = format!("{variable}=http://127.0.0.1:9");
        assert!(
            words.contains(&setting.as_str()),
            "the test stage does not set {variable}"
        );
    }
    assert!(
        words.contains(&"NO_PROXY="),
        "the test stage does not empty NO_PROXY"
    );
}

// A release publishes the readme, the licence, the notices and the source
// offer from the tree, and adds its entry to the change log: each file is
// there and not empty, and the source offer names the archive that the
// source-archive target writes.
#[test]
fn release_files_are_in_the_tree() {
    for name in [
        "README.md",
        "LICENSE",
        "THIRD-PARTY-NOTICES",
        "SOURCE-OFFER",
        "CHANGELOG.md",
        "VERSION",
    ] {
        assert!(!read(name).trim().is_empty(), "{name} is empty");
    }
    assert!(read("CHANGELOG.md").starts_with("# Changes\n"));
    assert!(read("SOURCE-OFFER").contains("sundog-<version>-source.tar.gz"));
}

/// The line that the hook stage prints in a tree that is no git clone.
const NO_CLONE: &str = "make: not a git clone, so no commit hooks to install";

/// Runs make with `args` in `tree`, a folder under the build's temporary
/// folder. The temporary folder is inside the product's own clone, so git is
/// kept from looking above it: otherwise a git command in `tree` would find
/// the product's repository, and a hook stage that ran git with no test for a
/// clone would pass here and change the product's own config.
#[track_caller]
fn make_in(tree: &Path, args: &[&str]) -> Run {
    run(make(tree)
        .args(args)
        .env("GIT_CEILING_DIRECTORIES", tree.parent().unwrap()))
    .passed()
}

/// A git that works on the repository that its arguments name. The tests
/// may run under a git hook, whose variables would point it at the hook's
/// repository instead.
fn git() -> Command {
    let mut command = Command::new("git");
    for variable in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        command.env_remove(variable);
    }
    command
}

// In a tree that is no git clone, as an unpacked source archive is, the
// hook stage says that it has nothing to install and passes, so that make
// check goes on to the build and the tests there.
#[test]
fn hook_stage_passes_in_a_tree_that_is_no_clone() {
    let tree = scratch("no-clone");
    std::fs::copy(product_path("Makefile"), tree.join("Makefile")).unwrap();
    let hook = make_in(&tree, &["hook"]);
    assert_eq!(hook.stdout, format!("{NO_CLONE}\n"));
}

// A copy of the product made by `git archive` has every tracked file and no
// `.git`. There make check prints the one line of the hook stage, passes
// it, and goes on to the format check, which passes on the copy too. The
// stages after it build the whole crate a second time, which is slow, so
// make is told to skip them; the stages up to the format check are the
// ones that differ between a clone and a copy. This needs a clone and git.
// A tree that is no clone, such as a source archive, is itself the case of
// hook_stage_passes_in_a_tree_that_is_no_clone; there, and where git is
// missing, the test says which of the two it lacks and passes.
#[test]
fn make_check_goes_past_the_hook_in_a_copy_made_by_git_archive() {
    if !product_path(".git").exists() {
        eprintln!("this tree is no git clone, so there is nothing to archive");
        return;
    }
    if git().arg("--version").output().is_err() {
        eprintln!("git is missing, so the copy cannot be made");
        return;
    }
    let folder = scratch("archive-copy");
    let archive = folder.join("archive.tar");
    run(git()
        .args(["-C", ROOT, "archive", "--format=tar", "HEAD", "--output"])
        .arg(&archive))
    .passed();
    let tree = folder.join("tree");
    std::fs::create_dir(&tree).unwrap();
    run(Command::new("tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&tree))
    .passed();
    assert!(tree.join("Makefile").exists() && !tree.join(".git").exists());

    let stdout = make_in(
        &tree,
        &[
            "-o",
            "clippy",
            "-o",
            "test",
            "-o",
            "licences",
            "-o",
            "comment-lint",
            "check",
        ],
    )
    .stdout;
    let lines: Vec<&str> = stdout.lines().collect();
    let hook = lines.iter().position(|line| *line == NO_CLONE);
    let fmt = lines.iter().position(|line| *line == "cargo fmt --check");
    assert!(
        matches!((hook, fmt), (Some(hook), Some(fmt)) if hook < fmt),
        "{stdout}"
    );
    assert_eq!(stdout.matches("not a git clone").count(), 1, "{stdout}");
}

// The two slow checks have their own make targets: `sway-check` runs the
// headless check of the binary, and `flatpak` builds the bundle and runs the
// same check through `flatpak run`. A release runs the two halves of the
// latter by the names `package` and `package-check`, and writes the source
// archive with `source-archive`. A target that is renamed or no longer runs
// its script would leave a check that passes without testing anything.
// `package` only builds the bundle: a release builds it once and then checks
// that copy, so a `package` that also ran the check would check a bundle
// before the release step that is meant to.
#[test]
fn make_has_the_targets_of_the_sway_and_flatpak_checks() {
    for (target, command) in [
        ("sway-check", "tools/sway-check.sh"),
        ("flatpak", "tools/flatpak.sh package"),
        ("flatpak", "tools/flatpak.sh check"),
        ("package", "tools/flatpak.sh package"),
        ("package-check", "tools/flatpak.sh check"),
        ("source-archive", "python3 tools/source-archive.py"),
    ] {
        assert!(
            make_runs(&[target], command),
            "make {target} does not run {command}"
        );
    }
    assert!(
        !make_runs(&["package"], "tools/flatpak.sh check"),
        "make package also runs the check of the bundle"
    );
}

// `make screenshots` makes the pictures of the README again with its tool.
// The tool needs a capture program that many machines lack, and the
// pictures are committed, so `make check` must not run it: a check that
// needs that program would fail on every machine without it.
#[test]
fn make_screenshots_runs_its_tool_and_is_no_stage_of_check() {
    let tool = "tools/screenshots.sh";
    assert!(
        make_runs(&["screenshots"], tool),
        "make screenshots does not run {tool}"
    );
    assert!(
        !make_runs(&["check"], tool),
        "make check also makes the screenshots"
    );
}

// The README shows three committed pictures: the popup, the settings page,
// and the popup with an alert. Each has to be there and be a PNG file: a
// picture that is missing, or saved in another format under the PNG name,
// would show as a broken image.
#[test]
fn readme_pictures_are_png_files() {
    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    for name in ["popup.png", "settings.png", "alerts.png"] {
        let path = product_path("docs/screenshots").join(name);
        let bytes = std::fs::read(&path).unwrap_or_else(|_| panic!("{name} is missing"));
        assert!(
            bytes.starts_with(&PNG_SIGNATURE),
            "{name} is not a PNG file"
        );
    }
}

// `make lang-fit` runs the one test that lays every page out with the
// shipped translations, by its exact path and with the tests that only a
// target asks for: a test filter that names no test would pass with
// nothing run, so the name must be that of a test of the file that is
// marked to be skipped by a plain run. The test reads the shipped
// catalogs, so `make check` never runs the target.
#[test]
fn make_lang_fit_runs_the_check_of_the_translations_outside_make_check() {
    let lang_fit = dry_run(&["lang-fit"]);
    let words: Vec<&str> = lang_fit
        .split_whitespace()
        .filter(|word| *word != "\\")
        .collect();
    let at = words
        .windows(2)
        .position(|pair| pair == ["cargo", "test"])
        .expect("make lang-fit runs no cargo test");
    let run = &words[at..];
    for word in ["--locked", "--exact", "--ignored"] {
        assert!(run.contains(&word), "make lang-fit does not pass {word}");
    }
    let path = run
        .iter()
        .find(|word| word.starts_with("applet::fit_tests::"))
        .expect("make lang-fit names no test of the layout of the translations");
    let name = path.rsplit("::").next().unwrap();
    let tests = read("src/applet/fit_tests.rs");
    let lines: Vec<&str> = tests.lines().collect();
    let place = lines
        .iter()
        .position(|line| line.trim() == format!("fn {name}() {{"))
        .unwrap_or_else(|| panic!("src/applet/fit_tests.rs has no test {name}"));
    assert!(
        lines[..place]
            .iter()
            .rev()
            .take_while(|line| line.trim().starts_with("#["))
            .any(|line| line.trim().starts_with("#[ignore")),
        "the test {name} is not skipped by a plain test run"
    );
    assert!(
        !dry_run(&["check"]).contains(name),
        "make check runs the check of the translations"
    );
}

/// The keys directly under the top-level key `key` of a YAML file, in their
/// order, with comment lines left out. The workflow is read line by line,
/// since the tests have no YAML parser and the file is written in this one
/// plain layout.
fn yaml_children(text: &str, key: &str) -> Vec<String> {
    let header = format!("{key}:");
    text.lines()
        .skip_while(|line| *line != header)
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(':').map(|(name, _)| name.to_string()))
        .collect()
}

// CI runs `make check` on every push, on every pull request, and when the
// owner starts it by hand, in the Debian container on the runner that GitHub
// hosts. It uses only the checkout and cache actions, each at its major
// version, so a minor release reaches CI by itself while a new major one
// waits until its inputs are checked. An old major version, a third action
// or a lost `make check` step would change what a green run proves, so the
// test expects the exact list. The workflow never names the event
// pull_request_target, which would run with the repository's secrets for a
// pull request from a fork.
#[test]
fn ci_runs_make_check_with_only_the_checkout_and_cache_actions() {
    let workflow = read(WORKFLOW);
    let lines: Vec<&str> = workflow.lines().map(str::trim).collect();
    let actions: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.trim_start_matches("- ").strip_prefix("uses:"))
        .map(str::trim)
        .collect();
    assert_eq!(actions, ["actions/checkout@v7", "actions/cache@v6"]);
    for line in [
        "runs-on: ubuntu-latest",
        "container: debian:13",
        "contents: read",
        "run: make check",
    ] {
        assert!(lines.contains(&line), "the workflow has no line {line}");
    }
    assert_eq!(
        yaml_children(&workflow, "on"),
        ["push", "pull_request", "workflow_dispatch"]
    );
    let mut code = workflow
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'));
    assert!(
        !code.any(|line| line.contains("pull_request_target")),
        "the workflow runs on pull_request_target"
    );
}

/// The values of the lines `key: "value",` of `text`, in order.
fn quoted_values(text: &str, key: &str) -> Vec<String> {
    let start = format!("{key}: \"");
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(start.as_str()))
        .filter_map(|rest| rest.strip_suffix("\","))
        .map(str::to_owned)
        .collect()
}

/// `text` without the items that only the tests build: each item under a
/// `#[cfg(test)]` line, up to the closing brace at the item's own indent, or
/// its one line when it ends there.
fn without_test_items(text: &str) -> String {
    let mut kept = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim() != "#[cfg(test)]" {
            kept.push_str(line);
            kept.push('\n');
            continue;
        }
        let Some(item) = lines.next() else { break };
        if item.trim_end().ends_with('{') {
            let indent = &item[..item.len() - item.trim_start().len()];
            let end = format!("{indent}}}");
            lines.by_ref().find(|line| line.trim_end() == end);
        }
    }
    kept
}

// The tests measure the popup in two font families, which CI installs for
// the tests only. sundog itself draws with the font that the user sets in
// COSMIC: it ships no font, loads none by path and names no family, so the
// families stay out of the bundle and out of the code that is built into
// it. The families and their packages are read from the table of the test
// helper, the one file that names them. The test expects CI to install
// both packages, the Flatpak manifest and every file it installs to name
// neither package nor family and to install no font file, and the sources
// outside their test modules to hold no family's name, no named family of
// the font type and no path of a font file.
#[test]
fn fonts_of_the_tests_stay_out_of_the_bundle_and_the_code() {
    let helper = read("src/applet/font_tests.rs");
    let families = quoted_values(&helper, "name");
    let packages = quoted_values(&helper, "package");
    assert_eq!(families.len(), 2, "the helper names {families:?}");
    assert_eq!(packages.len(), 2, "the helper names {packages:?}");

    let workflow = read(WORKFLOW);
    for package in &packages {
        assert!(
            workflow.split_whitespace().any(|word| word == package),
            "CI does not install {package}"
        );
    }

    let words: Vec<String> = families
        .iter()
        .chain(&packages)
        .map(|word| word.to_lowercase())
        .collect();
    let mut commands = Vec::new();
    build_commands(&manifest(), &mut commands);
    let mut bundled = vec![(MANIFEST.to_owned(), manifest_text())];
    for command in commands
        .iter()
        .filter(|command| command.starts_with("install "))
    {
        let source = command
            .split_whitespace()
            .nth(2)
            .expect("an install has a source");
        if !source.starts_with("target/") {
            bundled.push((source.to_owned(), read(source)));
        }
    }
    assert!(bundled.len() > 3, "the manifest installs {bundled:?}");
    let mut found = Vec::new();
    for (name, text) in &bundled {
        let lower = text.to_lowercase();
        for word in words.iter().filter(|word| lower.contains(word.as_str())) {
            found.push(format!("{name}: {word}"));
        }
    }
    for command in &commands {
        if command.contains(".ttf") || command.contains(".otf") {
            found.push(format!("the manifest installs a font: {command}"));
        }
    }

    let files = rust_files("src");
    assert!(
        files
            .iter()
            .any(|file| file.ends_with("src/applet/forecast.rs"))
    );
    let marks: Vec<String> = families
        .iter()
        .cloned()
        .chain(["Family::Name", ".ttf", ".otf"].map(str::to_owned))
        .collect();
    for file in files
        .iter()
        .filter(|file| !file.to_string_lossy().ends_with("_tests.rs"))
    {
        let text = without_test_items(&std::fs::read_to_string(file).unwrap());
        for line in text.lines() {
            for mark in marks.iter().filter(|mark| line.contains(mark.as_str())) {
                found.push(format!("{}: {mark} in {}", file.display(), line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// Every Rust file under the folder `name` of the product.
#[track_caller]
fn rust_files(name: &str) -> Vec<PathBuf> {
    let mut files = files_under(&product_path(name));
    files.retain(|file| file.extension().is_some_and(|end| end == "rs"));
    files
}

// The tests run as a user, as root in the CI container and as root of a
// user namespace in the offline release build, and each run must prove the
// same. So no Rust file of the sources or the tests asks for the user ID,
// calls the old helper with which three tests returned early as root, or
// prints a line that starts with the word skipped. A test that needs a
// refused write uses the read-only folder guard of the test helpers, which
// refuses it for root too.
#[test]
fn no_test_skips_itself_by_the_account_that_runs_it() {
    // Joined at run time, so that this file does not hold the words it
    // looks for and can be checked with the others.
    let words = [
        ["read_only_folders_", "refuse_writes"].concat(),
        ["get", "euid"].concat(),
        ["get", "uid"].concat(),
        ["\"skip", "ped"].concat(),
        ["\\nskip", "ped"].concat(),
    ];
    let files = [rust_files("src"), rust_files("tests")].concat();
    assert!(files.iter().any(|file| file.ends_with("src/testing.rs")));
    let mut found = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (number, line) in text.lines().enumerate() {
            for word in words.iter().filter(|word| line.contains(word.as_str())) {
                found.push(format!("{}:{}: {word}", file.display(), number + 1));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// Every command of the `build-commands` of `module` and of the modules
/// nested in it, in order.
fn build_commands(module: &serde_json::Value, commands: &mut Vec<String>) {
    for command in module["build-commands"].as_array().into_iter().flatten() {
        let command = command.as_str().expect("a build command is no string");
        commands.push(command.to_owned());
    }
    for nested in module["modules"].as_array().into_iter().flatten() {
        build_commands(nested, commands);
    }
}

/// The arguments with which the CI workflow starts the rustup installer.
/// rustup's own `--profile` picks which components it installs; it is no
/// cargo build profile, so this one line may hold the flag.
const RUSTUP_INSTALL: &str = "sh -s -- -y --profile minimal --default-toolchain none";

// A release builds the release profile once: in the one cargo command of
// the Flatpak manifest, which `make package` runs. A second build of it in
// a make target, a tool or CI would cost a release about ten more minutes
// and could ship a binary that the bundle's check never ran. So the
// manifest holds exactly that one cargo command, no other file of the
// build names a cargo release profile, and `make flatpak` prints the same
// commands as `make package package-check`, which is what a release runs.
// The test expects each of these to hold.
#[test]
fn only_the_bundle_builds_the_release_profile() {
    let mut commands = Vec::new();
    build_commands(&manifest(), &mut commands);
    assert!(!commands.is_empty(), "the manifest has no build commands");
    let cargo: Vec<&String> = commands
        .iter()
        .filter(|command| command.starts_with("cargo"))
        .collect();
    assert_eq!(cargo, ["cargo build --release --locked"]);

    let workflow = product_path(WORKFLOW);
    let mut files = files_under(&product_path("tools"));
    // Python leaves compiled copies of its modules in this folder. They are
    // no part of the tree.
    files.retain(|file| !file.parent().unwrap().ends_with("__pycache__"));
    files.extend([product_path("Makefile"), workflow.clone()]);
    for tool in ["tools/flatpak.sh", "tools/source-archive.py"] {
        assert!(files.contains(&product_path(tool)), "{tool} was not read");
    }
    let mut found = Vec::new();
    for file in &files {
        let bytes = std::fs::read(file).unwrap();
        for (number, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            let rustup = *file == workflow && line.trim() == RUSTUP_INSTALL;
            if line.contains("--release") || (line.contains("--profile") && !rustup) {
                let place = format!("{}:{}", file.display(), number + 1);
                found.push(format!("{place}: {}", line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");

    for command in ["tools/flatpak.sh package", "tools/flatpak.sh check"] {
        assert!(
            make_runs(&["flatpak"], command),
            "make flatpak does not run {command}"
        );
    }
    assert_eq!(
        dry_run(&["flatpak"]),
        dry_run(&["package", "package-check"])
    );
}

/// Writes the shell script `name` with `body` into `folder` and makes it
/// executable.
fn stand_in(folder: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = folder.join(name);
    write(&path, &format!("#!/bin/sh\n{body}\n"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// One run of the step that builds the bundle, in a scratch folder of its
/// own, with stand-ins for the programs that the build script starts.
struct PackageRun {
    /// Holds the folders `tree`, `home` and `records`, and is the working
    /// folder of the run.
    scratch: PathBuf,
    script: Run,
}

impl PackageRun {
    /// Copies the build script and the file it sources into an empty tree,
    /// puts stand-ins for flatpak, flatpak-builder and bwrap first on the
    /// PATH, and runs the script. `HOME` is an empty folder outside the
    /// tree, and the two variables that choose the build cache folder are
    /// removed, so that no value of the caller's environment reaches the
    /// script; `set` then sets the ones that the test is about, with the
    /// scratch folder to name paths in. `name` keeps the scratch folders of
    /// tests that run at the same time apart.
    fn new(name: &str, set: impl FnOnce(&mut Command, &Path)) -> Self {
        let scratch = scratch(name);
        for folder in ["tree/tools", "home", "stand-ins", "records"] {
            std::fs::create_dir_all(scratch.join(folder)).unwrap();
        }
        // The script names its tree by its own resolved path, so the expected
        // paths are resolved too.
        let scratch = std::fs::canonicalize(&scratch).unwrap();
        for file in ["tools/flatpak.sh", "tools/cache-dir.sh", "VERSION"] {
            let copy = scratch.join("tree").join(file);
            std::fs::copy(product_path(file), copy).unwrap();
        }
        // Each stand-in writes down the Flatpak folder it sees and its
        // arguments, one to a line. The builder's then fails, so that the
        // script stops before it looks for a bundle.
        let stand_ins = scratch.join("stand-ins");
        for (program, status) in [("flatpak", 0), ("flatpak-builder", 1), ("bwrap", 0)] {
            let record = scratch.join("records").join(program);
            let body = format!(
                "printf '%s\\n' \"${{FLATPAK_USER_DIR:-}}\" \"$@\" > '{}'\nexit {status}",
                record.display()
            );
            stand_in(&stand_ins, program, &body);
        }
        let path = std::env::var("PATH").unwrap_or_default();
        let mut command = Command::new("bash");
        command
            .arg(scratch.join("tree/tools/flatpak.sh"))
            .arg("package")
            .current_dir(&scratch)
            .env("PATH", format!("{}:{path}", stand_ins.display()))
            .env("HOME", scratch.join("home"))
            .env_remove("SUNDOG_CACHE_DIR")
            .env_remove("XDG_CACHE_HOME")
            .env_remove("FLATPAK_USER_DIR");
        set(&mut command, &scratch);
        let script = run(&mut command);
        Self { scratch, script }
    }

    /// The lines that the stand-in for `program` wrote: the Flatpak folder,
    /// then its arguments.
    fn record(&self, program: &str) -> Vec<String> {
        let record = self.scratch.join("records").join(program);
        std::fs::read_to_string(record)
            .unwrap_or_else(|error| {
                panic!(
                    "{program} was not started ({error}): {}",
                    self.script.stderr
                )
            })
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Asserts that flatpak, which adds the remote, and flatpak-builder,
    /// which installs the runtimes, both got the Flatpak folder `expected`.
    /// With two different folders the builder would not find the remote.
    fn assert_flatpak_folder(&self, expected: &Path) {
        for program in ["flatpak", "flatpak-builder"] {
            assert_eq!(Path::new(&self.record(program)[0]), expected, "{program}");
        }
    }
}

/// The names of the entries of `folder`, sorted.
fn entries(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

// The Flatpak builder keeps its downloads and caches in its state folder.
// At a fixed path outside the tree, that folder would be shared by a
// release built from a fresh clone and a build by hand, so one build could
// pass on what the other left there. The test runs the step that builds the
// bundle with SUNDOG_CACHE_DIR set to a folder outside the tree. It expects
// the builder to get the state folder target/flatpak/state of that tree,
// every path the builder is handed to be inside the tree, the Flatpak
// installation to be in the folder that the variable names, and the home
// folder to stay empty.
#[test]
fn flatpak_builder_keeps_its_state_inside_the_tree() {
    let run = PackageRun::new("builder-state", |command, scratch| {
        command.env("SUNDOG_CACHE_DIR", scratch.join("chosen"));
    });
    let tree = run.scratch.join("tree");
    run.assert_flatpak_folder(&run.scratch.join("chosen/flatpak-user"));
    assert!(entries(&run.scratch.join("home")).is_empty());
    let record = run.record("flatpak-builder");
    let arguments: Vec<&str> = record[1..].iter().map(String::as_str).collect();
    let state = tree.join("target/flatpak/state");
    let state = format!("--state-dir={}", state.display());
    assert!(arguments.contains(&state.as_str()), "{arguments:#?}");
    let mut paths = 0;
    for argument in &arguments {
        let value = argument.split_once('=').map_or(*argument, |pair| pair.1);
        if value.starts_with('/') {
            paths += 1;
            let inside = Path::new(value).starts_with(&tree);
            assert!(inside, "{argument} is outside the tree");
        }
    }
    // The state folder, the repo, the build folder and the manifest.
    assert_eq!(paths, 4, "{arguments:#?}");
}

// Someone who builds the bundle without choosing a folder has neither
// SUNDOG_CACHE_DIR nor, on most systems, XDG_CACHE_HOME set. The test runs
// the build step that way and expects the Flatpak installation in
// sundog-build under ~/.cache, and nothing else made in the home folder, so
// that removing that one folder frees everything the build left there.
#[test]
fn flatpak_folder_is_in_the_home_cache_when_no_variable_is_set() {
    let run = PackageRun::new("cache-default", |_, _| {});
    let home = run.scratch.join("home");
    run.assert_flatpak_folder(&home.join(".cache/sundog-build/flatpak-user"));
    assert_eq!(entries(&home), [".cache"]);
    assert_eq!(entries(&home.join(".cache")), ["sundog-build"]);
}

// A variable that is set to the empty text counts as not set, as a shell
// user expects; taken as a folder, it would name none, and the build would
// stop. The test runs the build step with an empty SUNDOG_CACHE_DIR and
// with XDG_CACHE_HOME set. It expects the Flatpak installation in
// sundog-build under XDG_CACHE_HOME, and an empty home folder.
#[test]
fn empty_cache_variable_means_the_cache_folder_of_the_account() {
    let run = PackageRun::new("cache-empty", |command, scratch| {
        command
            .env("SUNDOG_CACHE_DIR", "")
            .env("XDG_CACHE_HOME", scratch.join("account-cache"));
    });
    let account = run.scratch.join("account-cache");
    run.assert_flatpak_folder(&account.join("sundog-build/flatpak-user"));
    assert!(entries(&run.scratch.join("home")).is_empty());
}

// A relative folder would name another place as soon as a program runs in
// another working folder, and the runtimes would be downloaded twice. The
// test runs the build step with a relative SUNDOG_CACHE_DIR. It expects exit
// 1, a message that names the variable, none of the programs started, and
// the folder not made.
#[test]
fn relative_cache_folder_is_refused_before_anything_runs() {
    let run = PackageRun::new("cache-relative", |command, _| {
        command.env("SUNDOG_CACHE_DIR", "relative/cache");
    });
    let stderr = &run.script.stderr;
    assert_eq!(run.script.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("SUNDOG_CACHE_DIR"), "{stderr}");
    let started = entries(&run.scratch.join("records"));
    assert!(started.is_empty(), "{started:?} ran");
    assert!(!run.scratch.join("relative").exists());
}

// The tests of the build step show how tools/cache-dir.sh chooses the build
// cache folder. They speak for the other scripts too only while every script
// takes the folder from that file. The test reads each script that uses the
// folder and expects the line that sources the file, and no line of code
// that sets cache_root, reads SUNDOG_CACHE_DIR or names the default folder
// itself.
#[test]
fn every_script_takes_the_cache_folder_from_one_file() {
    for (script, source) in [
        ("tools/flatpak.sh", "source \"$root/tools/cache-dir.sh\""),
        ("tools/sway-check.sh", "source \"$here/cache-dir.sh\""),
        ("tools/screenshots.sh", "source \"$here/cache-dir.sh\""),
        (
            "tests/sway-check-test.sh",
            "source \"$here/../tools/cache-dir.sh\"",
        ),
    ] {
        let text = read(script);
        let code: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .collect();
        assert!(code.contains(&source), "{script} does not run: {source}");
        for own in [
            "cache_root=",
            "cache_root+=",
            "SUNDOG_CACHE_DIR",
            "sundog-build",
        ] {
            let line = code.iter().find(|line| line.contains(own));
            assert!(line.is_none(), "{script} has its own rule: {line:?}");
        }
    }
}

/// The first word of `text` that is a number of the project's internal
/// records, in each form that the comment lint knows: one of a few capital
/// letters, a hyphen and a number; for the letter C a lower-case word
/// between the two; a P with a number, a hyphen, then a D with a number; and
/// an X with a lower-case word or a number after the hyphen.
fn internal_number(text: &str) -> Option<&str> {
    let is_number = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let is_name = |part: &&str| part.starts_with(char::is_alphabetic);
    let is_lower =
        |part: &&str| part.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit());
    let numbered =
        |part: &str, letter: char| part.strip_prefix(letter).is_some_and(|n| is_number(&n));
    text.split(|c: char| !c.is_alphanumeric() && c != '-')
        .find(|word| {
            let parts: Vec<&str> = word.split('-').collect();
            (0..parts.len()).any(|at| match parts[at] {
                "R" | "F" | "Q" | "IQ" | "OI" | "D" | "K" => {
                    parts.get(at + 1).is_some_and(is_number)
                }
                "C" => {
                    parts.get(at + 1).is_some_and(is_name)
                        && parts.get(at + 2).is_some_and(is_number)
                }
                "X" => parts.get(at + 1).is_some_and(is_lower),
                part => {
                    numbered(part, 'P') && parts.get(at + 1).is_some_and(|next| numbered(next, 'D'))
                }
            })
        })
}

// Each recorded answer of the test data has a .meta file, whose source line
// says where the answer comes from: received live, written by hand, or
// derived from another answer and how. The public reads that line and has no
// list of the project's internal rule numbers, so a number there explains
// nothing. The test reads the source line of every .meta file and expects
// words alone.
#[test]
fn source_lines_of_the_test_data_name_no_internal_numbers() {
    let mut files = files_under(&product_path("tests/data"));
    files.retain(|file| file.extension().is_some_and(|end| end == "meta"));
    assert!(!files.is_empty(), "no .meta file under tests/data");
    let mut found = Vec::new();
    for file in &files {
        let name = file.strip_prefix(ROOT).unwrap().display();
        let text = std::fs::read_to_string(file)
            .unwrap_or_else(|error| panic!("cannot read {name}: {error}"));
        let sources: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix("source:"))
            .collect();
        assert_eq!(sources.len(), 1, "{name} has not one source line");
        if let Some(word) = internal_number(sources[0]) {
            found.push(format!("{name}: {word}"));
        }
    }
    assert!(found.is_empty(), "internal numbers in: {found:#?}");
}

// The test of the source lines passes on clean data whether or not its
// search works. This one gives the search each kind of internal number,
// alone, between other signs and inside a longer word, and expects it found;
// then ordinary words with hyphens and digits, and expects nothing.
#[test]
fn internal_numbers_are_found_and_ordinary_words_are_not() {
    // Each number is put together from its two sides, so that the comment
    // lint, which reads the strings of the tests too, does not take the
    // examples for real numbers.
    for (head, tail) in [
        ("R", "12"),
        ("F", "12"),
        ("Q", "12"),
        ("IQ", "12"),
        ("OI", "12"),
        ("C-data", "12"),
        ("D", "12"),
        ("K", "12"),
        ("P3", "D12"),
        ("X", "name"),
    ] {
        let number = format!("{head}-{tail}");
        for text in [
            number.clone(),
            format!("derived: a list ({number}), cut"),
            format!("derived: {number}/next"),
        ] {
            assert_eq!(internal_number(&text), Some(number.as_str()), "{text}");
        }
        let longer = format!("pre-{number}");
        assert_eq!(internal_number(&longer), Some(longer.as_str()));
    }
    for text in [
        "live",
        "derived: the answer with the offset -25200 at 2026-12-07T19:15-07:00",
        "derived: nws/hand/unavailable-503 without hourly.dew_point_2m",
        "derived: a C-shaped list, UTF-8, the unit F, R-value and Q",
    ] {
        assert_eq!(internal_number(text), None, "{text}");
    }
}
