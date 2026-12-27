//! Tests of the commit-msg hook, `hooks/commit-msg`, on made-up messages
//! under `target/`. Besides the checks of the comment lint, the hook refuses
//! a subject or body line longer than 72 characters.

#[path = "common/command.rs"]
mod command;
mod common;
#[path = "common/scratch.rs"]
mod scratch;
#[path = "common/terms.rs"]
mod terms;

use command::{Run, run};
use common::product_path;
use scratch::{scratch, write};
use std::process::Command;
use terms::made_up_terms;

/// Runs the hook on `message`, written as the message file of a commit in a
/// folder of its own for the test, with the made-up terms file there.
#[track_caller]
fn hook(test: &str, message: &str) -> Run {
    let folder = scratch(&format!("commit-msg/{test}"));
    let file = folder.join("COMMIT_EDITMSG");
    write(&file, message);
    let mut hook = Command::new(product_path("hooks/commit-msg"));
    run(made_up_terms(hook.arg(&file), &folder).env_remove("CI"))
}

const TRAILER: &str = "Co-Authored-By: Claude <noreply@anthropic.com>";

// A subject and a body line of exactly 72 characters pass, and so do a
// longer trailer, a longer comment line and a longer line under the
// scissors line, none of which stays in the commit as text to read.
#[test]
fn lines_of_72_characters_and_long_trailers_and_comments_pass() {
    let line = "a".repeat(72);
    let long = "b".repeat(90);
    let message = format!(
        "{line}\n\n{line}\n\n{TRAILER} {long}\n# {long}\n\
         # ------------------------ >8 ------------------------\n{long}\n"
    );
    hook("pass", &message).passed();
}

// A subject of 73 characters fails, and so does a body line of 73
// characters, each with the number of its line and its length.
#[test]
fn a_subject_or_body_line_of_73_characters_fails() {
    let line = "a".repeat(73);
    for (test, message, number) in [
        ("subject", format!("{line}\n\n{TRAILER}\n"), 1),
        ("body", format!("Fix it\n\nshort\n{line}\n\n{TRAILER}\n"), 4),
    ] {
        let output = hook(test, &message);
        assert!(!output.status.success(), "{test}");
        let report = output.stderr;
        assert!(
            report.contains(&format!("line {number}: 73 characters, more than 72")),
            "{test}: {report}"
        );
    }
}
