//! The private terms that the lint tests give the comment lint and the
//! commit-msg hook. The project's own list of private terms stays outside
//! the product, so each test writes a terms file of one made-up term, and
//! the lint runs the same with and without the project's list.

use std::path::Path;
use std::process::Command;

/// The made-up private term of the terms file.
pub const TERM: &str = "quillbramble";

/// Writes the terms file `terms.txt`, which holds `TERM` alone, into
/// `folder`, and points the setting `LINT_TERMS` of `command` at it.
#[track_caller]
pub fn made_up_terms<'a>(command: &'a mut Command, folder: &Path) -> &'a mut Command {
    let terms = folder.join("terms.txt");
    crate::scratch::write(&terms, &format!("{TERM}\n"));
    command.env("LINT_TERMS", terms)
}
