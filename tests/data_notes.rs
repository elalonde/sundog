//! Checks of the notes on where the test data comes from: the source line of
//! each `.meta` file under `tests/data`. The public reads that line and has
//! no list of the project's internal rule numbers, so a number there would
//! explain nothing. A second test gives the search for such numbers made-up
//! examples, because on clean data a search that finds nothing would pass
//! unnoticed.

mod common;
#[path = "common/walk.rs"]
mod walk;

use common::{ROOT, product_path};
use walk::files_under;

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
