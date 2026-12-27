//! Checks the facts in the README, the only written help that a user of
//! Sundog gets: the place examples are ones the applet accepts, the unit
//! and format choices are the ones the settings page shows, the app icon
//! and the two pictures are files in the tree, and the commands, credits
//! and licence files are the right ones. The README and the change log also
//! write the applet's name as a person reads it, Sundog, outside code and
//! paths.

mod common;
#[path = "common/read.rs"]
mod read;

use common::product_path;
use read::read;

fn readme() -> String {
    read("README.md")
}

/// The text of the part whose heading line is `## <title>`, up to the next
/// heading of the same level.
fn part(readme: &str, title: &str) -> String {
    let heading = format!("## {title}");
    let start = readme
        .lines()
        .position(|line| line.trim_end() == heading)
        .unwrap_or_else(|| panic!("the README has no part \"{title}\""));
    readme
        .lines()
        .skip(start + 1)
        .take_while(|line| !line.starts_with("## "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The opening of the README: the text after the title line `# Sundog` and
/// before the heading `## Install`. It has no heading of its own, so
/// `part` cannot find it.
fn opening(readme: &str) -> String {
    readme
        .lines()
        .skip_while(|line| line.trim_end() != "# Sundog")
        .skip(1)
        .take_while(|line| line.trim_end() != "## Install")
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text with every run of spaces and line breaks made one space, so
/// that a phrase matches however its paragraph is wrapped.
fn flowed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first link `[text](address)` of `text`, as the byte range of the
/// whole link, its text and its address. A bracket that opens no link is
/// skipped.
fn next_link(text: &str) -> Option<(usize, usize, &str, &str)> {
    let mut from = 0;
    while let Some(offset) = text[from..].find('[') {
        let open = from + offset;
        let after = &text[open + 1..];
        if let Some(close) = after.find(']') {
            let label = &after[..close];
            let tail = &after[close + 1..];
            if !label.contains('[')
                && tail.starts_with('(')
                && let Some(end) = tail.find(')')
            {
                let stop = open + 1 + close + 1 + end + 1;
                return Some((open, stop, label, &tail[1..end]));
            }
        }
        from = open + 1;
    }
    None
}

/// Every link of `text`, with whether it is an image (`![alt](file)`), its
/// text and its address.
fn links(text: &str) -> Vec<(bool, String, String)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((start, stop, label, target)) = next_link(rest) {
        let image = rest[..start].ends_with('!');
        found.push((image, label.to_string(), target.to_string()));
        rest = &rest[stop..];
    }
    found
}

/// Whether `text` shows the picture `file` as an image with alt text that
/// is not blank.
fn shows_with_alt_text(text: &str, file: &str) -> bool {
    links(text)
        .iter()
        .any(|(image, alt, target)| *image && target == file && !alt.trim().is_empty())
}

/// The texts between backticks.
fn code_spans(text: &str) -> Vec<String> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The rows of the tables of `text`, each as its cells, without the line
/// under the header.
fn table_rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|line| line.trim_start().starts_with('|'))
        .map(|line| {
            let cells: Vec<String> = line
                .trim()
                .split('|')
                .map(|c| c.trim().to_string())
                .collect();
            cells[1..cells.len() - 1].to_vec()
        })
        .filter(|cells| {
            !cells
                .iter()
                .all(|c| c.chars().all(|ch| ch == '-' || ch == ':'))
        })
        .collect()
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            let byte = u8::from_str_radix(&text[at + 1..at + 3], 16).expect("a bad escape");
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).expect("an escape that is not UTF-8")
}

/// The searches of the recorded answers of the place search that found at
/// least one place: the text that was typed and the first result.
fn recorded_searches() -> Vec<(String, String)> {
    let live = product_path("tests/data/geo/live");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&live).expect("cannot list the recorded searches") {
        let path = entry.expect("cannot read the recorded searches").path();
        if path.extension().is_none_or(|e| e != "meta") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let outcome = format!("tests/data/expected/geo/outcomes/{stem}.json");
        if !product_path(&outcome).is_file() {
            continue;
        }
        let meta = std::fs::read_to_string(&path).unwrap();
        let typed = meta
            .lines()
            .find_map(|line| line.strip_prefix("url: "))
            .and_then(|url| url.split_once('?'))
            .and_then(|(_, query)| query.split('&').find_map(|p| p.strip_prefix("name=")))
            .map(percent_decoded);
        let outcome: serde_json::Value = serde_json::from_str(&read(&outcome)).unwrap();
        if let (Some(typed), Some(first)) = (typed, outcome["results"][0]["label"].as_str()) {
            found.push((typed, first.to_string()));
        }
    }
    found
}

/// The coordinates that the settings page accepts in its table of cases:
/// the text typed and the title that My places then shows, the latitude and
/// the longitude with a comma and a space between them.
fn accepted_coordinates() -> Vec<(String, String)> {
    read("tests/data/expected/settings/coordinates.tsv")
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            (cells.get(1) == Some(&"ok")).then(|| {
                (
                    cells[0].trim_matches('"').to_string(),
                    cells[4].replacen(',', ", ", 1),
                )
            })
        })
        .collect()
}

// Every place example in the table of the settings part works as the README
// says: a search example is a search that a recorded answer holds, and its
// result is that answer's first place; a coordinates example is a text that
// the settings page accepts, and its result is the title that My places
// shows. The table has a search row, a row with signed numbers and a row
// with hemisphere letters, so that a reader sees every kind of input.
#[test]
fn readme_place_examples_are_ones_the_applet_accepts() {
    let settings = part(&readme(), "Settings");
    let searches = recorded_searches();
    let coordinates = accepted_coordinates();
    let (mut searched, mut signed, mut lettered) = (0, 0, 0);
    for row in table_rows(&settings) {
        let field = row[0].to_lowercase();
        if field != "search" && field != "coordinates" {
            continue;
        }
        let spans = code_spans(&row.join(" | "));
        let (typed, result) = (spans[0].clone(), spans[spans.len() - 1].clone());
        if field == "search" {
            assert!(
                searches.contains(&(typed.clone(), result.clone())),
                "no recorded search for \"{typed}\" gives \"{result}\" first"
            );
            searched += 1;
        } else {
            assert!(
                coordinates.contains(&(typed.clone(), result.clone())),
                "the settings page does not take \"{typed}\" as \"{result}\""
            );
            if typed.contains(['N', 'S', 'E', 'W']) {
                lettered += 1;
            } else {
                signed += 1;
            }
        }
    }
    assert!(searched > 0, "the settings part has no search example");
    assert!(
        signed > 0,
        "the settings part has no example with signed numbers"
    );
    assert!(
        lettered > 0,
        "the settings part has no example with hemisphere letters"
    );
}

// The settings part shows every choice of the three items of Units and
// formats as the page writes it, so that a reader knows what to pick.
#[test]
fn readme_settings_show_every_unit_and_format_choice() {
    let spans = code_spans(&part(&readme(), "Settings"));
    for choice in [
        "Units",
        "Clock",
        "Decimal mark",
        "System settings",
        "°F, mph, in",
        "°C, km/h, cm",
        "12-hour (6:10 PM)",
        "24-hour (18:10)",
        "0.6",
        "0,6",
    ] {
        assert!(
            spans.iter().any(|span| span == choice),
            "the settings part does not show the choice \"{choice}\""
        );
    }
}

// The README shows the app icon from its file in the tree, the opening the
// picture of the popup, the settings part the picture of the settings page,
// and the alerts part the picture of an alert, each with alt text that says
// what it shows to a reader who cannot see it. A renamed or moved file
// would leave a broken image, and a picture of the popup moved out of the
// opening would no longer be the first thing a reader sees.
#[test]
fn readme_shows_the_app_icon_and_its_three_pictures_with_alt_text() {
    let readme = readme();
    let icon = "data/icons/hicolor/scalable/apps/io.github.elalonde.sundog.svg";
    assert!(
        shows_with_alt_text(&readme, icon),
        "the README does not show the app icon with alt text"
    );
    assert!(
        product_path(icon).is_file(),
        "the app icon that the README shows is not in the tree"
    );
    let popup = "docs/screenshots/popup.png";
    assert!(
        shows_with_alt_text(&opening(&readme), popup),
        "the opening of the README does not show {popup} with alt text"
    );
    assert!(product_path(popup).is_file(), "{popup} is missing");
    for (title, picture) in [
        ("Settings", "docs/screenshots/settings.png"),
        ("Alerts", "docs/screenshots/alerts.png"),
    ] {
        assert!(
            shows_with_alt_text(&part(&readme, title), picture),
            "the part \"{title}\" does not show {picture} with alt text"
        );
        assert!(product_path(picture).is_file(), "{picture} is missing");
    }
}

// The install, build and licence parts keep the commands and file names
// that a reader copies: a changed command would fail when pasted.
#[test]
fn readme_keeps_the_commands_and_names_to_install_build_and_license() {
    let readme = readme();
    let install = flowed(&part(&readme, "Install"));
    for words in [
        "flatpak install --user sundog-<version>.flatpak",
        "https://github.com/elalonde/sundog/releases",
        "flatpak install --user target/flatpak/sundog.flatpak",
        "flatpak uninstall --user io.github.elalonde.sundog",
    ] {
        assert!(
            install.contains(words),
            "the install part does not hold \"{words}\""
        );
    }
    let build = flowed(&part(&readme, "Build"));
    for words in [
        "make check",
        "CI=true make check",
        "make flatpak",
        "target/flatpak/sundog.flatpak",
        "make version-bump VERSION=X.Y.Z",
        "make package",
        "make package-check",
        "make source-archive",
        "sundog-<version>-source.tar.gz",
    ] {
        assert!(
            build.contains(words),
            "the build part does not hold \"{words}\""
        );
    }
    let licence = part(&readme, "Licence");
    for name in [
        "LICENSE",
        "THIRD-PARTY.md",
        "THIRD-PARTY-NOTICES",
        "SOURCE-OFFER",
    ] {
        assert!(
            licence.contains(name),
            "the licence part does not name {name}"
        );
    }
}

// The install part gives the exact commands that install and remove the
// Debian package, and the build part names the tool that `make package`
// needs to write it. A reader pastes the commands, so a changed package
// name or a `dpkg -i` in place of `apt install`, which would skip the
// libraries the program needs, would leave a broken install.
#[test]
fn readme_keeps_the_commands_of_the_debian_package() {
    let readme = readme();
    let install = flowed(&part(&readme, "Install"));
    for words in [
        "sudo apt install ./cosmic-ext-applet-sundog_<version>_amd64.deb",
        "sudo apt remove cosmic-ext-applet-sundog",
    ] {
        assert!(
            install.contains(words),
            "the install part does not hold \"{words}\""
        );
    }
    let build = flowed(&part(&readme, "Build"));
    assert!(
        build.contains("dpkg-deb"),
        "the build part does not name dpkg-deb"
    );
}

fn starts_a_word(text: &str, start: &str) -> bool {
    text.match_indices(start).any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    })
}

// The credits give what the licence CC BY 4.0 and the terms of the data ask
// for: the Open-Meteo credit linked to its site, the licence linked to its
// text, the note that Sundog converts and rounds the values, where the
// models are listed, the non-commercial terms of the free API, and the
// sources of the US forecast and of the place search, each with its link.
#[test]
fn readme_credits_the_data_with_the_terms_and_links_of_its_licences() {
    let credits = flowed(&part(&readme(), "Credits"));
    let found = links(&credits);
    let linked = |text: Option<&str>, target: &str| {
        found.iter().any(|(image, label, to)| {
            !image && to == target && text.is_none_or(|t| label.eq_ignore_ascii_case(t))
        })
    };
    assert!(
        linked(
            Some("weather data by Open-Meteo.com"),
            "https://open-meteo.com/"
        ),
        "the credits do not link the Open-Meteo credit to its site"
    );
    assert!(
        linked(
            Some("CC BY 4.0"),
            "https://creativecommons.org/licenses/by/4.0/"
        ),
        "the credits do not link the licence CC BY 4.0"
    );
    // The forecast of Open-Meteo and the place names of GeoNames are both
    // under CC BY 4.0, so the paragraph that credits each one links the
    // licence. A check of the whole part would pass with one link left.
    let licence = "(https://creativecommons.org/licenses/by/4.0/)";
    for credit in [
        "[weather data by Open-Meteo.com]",
        "(https://www.geonames.org/)",
    ] {
        let paragraph = part(&readme(), "Credits")
            .split("\n\n")
            .map(flowed)
            .find(|paragraph| paragraph.contains(credit))
            .unwrap_or_else(|| panic!("the credits have no paragraph with {credit}"));
        assert!(
            paragraph.contains(&format!("[CC BY 4.0]{licence}")),
            "the credit {credit} does not link the licence CC BY 4.0"
        );
    }
    for target in [
        "https://open-meteo.com/en/licence",
        "https://www.weather.gov/",
        "https://www.geonames.org/",
    ] {
        assert!(linked(None, target), "the credits do not link {target}");
    }
    let lower = credits.to_lowercase();
    for word in [
        "geonames",
        "non-commercial",
        "national weather service",
        "convert",
        "round",
    ] {
        assert!(
            starts_a_word(&lower, word),
            "the credits do not say \"{word}\""
        );
    }
}

/// The places in `text` where the word sundog is written in lower case as
/// a name that a person reads, each as `file:line: line`. The lower case
/// is the identifier of the binary, the app ID and the files, so it is
/// left alone in a fenced or indented code block, in a code span, and in
/// a word that is an address or a file path, which holds a slash, a dot,
/// a colon, a tilde or an at sign once its outer punctuation is trimmed.
fn lower_case_names(file: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut fenced = false;
    for (index, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || line.starts_with("    ") || line.starts_with('\t') {
            continue;
        }
        // The text between backticks is code; a link's text and its
        // address are split so that the address cannot hide the text.
        let prose = line
            .split('`')
            .step_by(2)
            .collect::<Vec<_>>()
            .join(" ")
            .replace("](", "] (");
        let named = prose.split_whitespace().any(|token| {
            let word = token.trim_matches(|c: char| !c.is_alphanumeric());
            !word.contains(['/', '.', ':', '~', '@'])
                && word
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|part| part == "sundog")
        });
        if named {
            found.push(format!("{file}:{}: {line}", index + 1));
        }
    }
    found
}

// The search for the lower-case name finds it in a heading, a sentence, a
// possessive and a link's text, and leaves it in code, an address and file
// paths, so the check of the README and the change log can fail at all and
// does not flag identifiers.
#[test]
fn the_name_check_finds_lower_case_names_and_leaves_identifiers() {
    let text = "# sundog\n\
                Settings and About sundog.\n\
                The icons are sundog's own.\n\
                See [sundog](https://github.com/elalonde/sundog).\n\
                Run `cosmic-ext-applet-sundog` or open ~/.config/cosmic/io.github.elalonde.sundog/v1/.\n\
                The bundle sundog-0.2.0.flatpak and https://github.com/elalonde/sundog.\n\
                \n\
                \x20   flatpak uninstall --user io.github.elalonde.sundog\n\
                ```\n\
                sundog\n\
                ```\n\
                The name Sundog, as COSMIC Settings lists it.\n";
    let found: Vec<usize> = lower_case_names("t", text)
        .iter()
        .map(|place| place.split(':').nth(1).unwrap().parse().unwrap())
        .collect();
    assert_eq!(found, [1, 2, 3, 4]);
}

// The README and the change log write the applet's name as Sundog wherever
// it is a word of a sentence or a heading, as COSMIC Settings lists it; the
// lower case stays only where it is an identifier: in code, an address or
// a file path. The README's first line is the heading of that name.
#[test]
fn readme_and_change_log_write_the_name_with_a_capital_s() {
    let readme = readme();
    assert_eq!(readme.lines().next(), Some("# Sundog"));
    let changes = read("CHANGELOG.md");
    let mut found = lower_case_names("README.md", &readme);
    found.extend(lower_case_names("CHANGELOG.md", &changes));
    assert!(
        found.is_empty(),
        "the name is written in lower case:\n{}",
        found.join("\n")
    );
}
