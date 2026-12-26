//! Checks of the build cache folder, in which the build tools keep what they
//! download. The tests run the step of `tools/flatpak.sh` that builds the
//! bundle, with stand-ins for the programs it starts, and check that every
//! script takes the folder from `tools/cache-dir.sh`. A wrong folder would
//! let a release built from a fresh clone share the builder's state with a
//! build by hand, leave files behind in the home folder, or download the
//! runtimes twice.

// The tests read how a run ended themselves, so they do not call the method
// of `Run` that asserts success, which the compiler would report as unused.
#[path = "common/command.rs"]
#[allow(dead_code)]
mod command;
mod common;
#[path = "common/read.rs"]
mod read;
#[path = "common/scratch.rs"]
mod scratch;

use command::{Run, run};
use common::product_path;
use read::read;
use scratch::{scratch, write};
use std::path::{Path, PathBuf};
use std::process::Command;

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
