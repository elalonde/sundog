//! Tests of the texts that a translation makes too long for the popup at
//! its least width: the lines that the applet logs for them when the start
//! option opens the popup, and the check of every page against the
//! translations that ship, which `make lang-fit` runs, together with its
//! check that each shipped catalog holds every message.

use super::*;

use super::font_tests::{FAMILIES, in_family};
use super::test_applet::new_applet;
use crate::i18n::{Catalogs, Environment, Language, Width};
use crate::provider::ProviderError;
use crate::test_inputs::page_inputs;
use crate::test_provider::{Almanac, Silent};
use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{I18nAssets, LanguageLoader};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The path in the test binary of the check of the shipped translations,
/// which `make lang-fit` runs by this name.
const SHIPPED_CHECK: &str =
    "applet::fit_tests::no_shipped_translation_cuts_a_text_at_the_least_width";

/// The variable that hands the check of the shipped translations another
/// catalog folder, so that a test can show it failing on a stand-in.
const CATALOGS_VAR: &str = "SUNDOG_FIT_CATALOGS";

/// The Esperanto test catalog with a text for the place line that wraps to
/// three lines or more where the English text takes one, and a label of
/// the About entry of the menu that makes the two menu buttons wider than
/// the popup.
const TOO_LONG: &str = "
panel-no-place = Neniu loko estas elektita, do elektu lokon en la agordoj por vidi la veteron de via loko ĉiutage kaj ĉiuhore
popup-menu-about = Pri Sundog, la vetera aplikaĵeto de la panelo de la labortablo
";

/// A new folder `name` laid out as the catalog folder, with the English
/// catalog of the applet and the Esperanto test catalog followed by
/// `added`, whose messages take the place of those of the same ID.
fn stand_in_catalogs(name: &str, added: &str) -> PathBuf {
    let folder = crate::testing::scratch(name);
    let english = Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n/en/sundog.ftl");
    std::fs::create_dir_all(folder.join("en")).unwrap();
    std::fs::copy(english, folder.join("en/sundog.ftl")).unwrap();
    let test_catalog = crate::testing::data("loc/eo/sundog.ftl");
    // Fluent keeps the first text of a message given twice, so a message
    // of the test catalog that `added` gives again is left out.
    let ids: Vec<String> = added
        .lines()
        .filter_map(|line| Some(format!("{} =", line.split_once(" = ")?.0)))
        .collect();
    let mut text: String = std::fs::read_to_string(test_catalog)
        .unwrap()
        .lines()
        .filter(|line| !ids.iter().any(|id| line.starts_with(id.as_str())))
        .map(|line| format!("{line}\n"))
        .collect();
    text.push_str(added);
    std::fs::create_dir_all(folder.join("eo")).unwrap();
    std::fs::write(folder.join("eo/sundog.ftl"), text).unwrap();
    folder
}

/// Chooses Esperanto for this thread among the catalogs of `folder`.
fn choose_esperanto(folder: &Path) {
    let environment = Environment {
        lang: Some("eo".to_owned()),
        ..Environment::default()
    };
    let language = Language::new(&Catalogs::from_folder(folder), &environment);
    crate::i18n::testing::choose(Box::leak(Box::new(language)));
}

/// An applet with no place, as the sway check starts it: no request, and
/// the forecast page that says that no place is set.
fn applet_with_no_place() -> Sundog {
    let provider = Arc::new(Almanac::new(Arc::new(Silent)));
    new_applet(Refresh::new(provider, None))
}

/// The lines that the applet with no place logs from the moment its popup
/// opens on the forecast page, by the start option or by a press of the
/// panel button, until the popup has reached the screen.
fn logged_when_shown(by_start_option: bool) -> Vec<String> {
    let mut applet = applet_with_no_place();
    let main = applet.core.main_window_id().unwrap();
    if by_start_option {
        applet.popup = Popup::Starting(Some(Page::Forecast));
        applet.send(Message::Opened(main, Size::new(40.0, 36.0)));
    } else {
        applet.send(Message::Opened(main, Size::new(40.0, 36.0)));
        applet.send(Message::Pressed(super::tests::button()));
    }
    let open = applet.popup.surface().expect("the popup opens");
    let _ = crate::take_logged();
    applet.send(Message::Opened(open.id, Size::new(480.0, 400.0)));
    crate::take_logged()
}

// With a translation whose place line wraps to more lines than the English
// one and whose About label widens the menu past the popup's least width,
// the popup opened by the start option logs one line for each of the two
// texts, before the line that the popup was shown.
#[test]
fn the_start_option_logs_each_text_that_a_translation_cuts() {
    choose_esperanto(&stand_in_catalogs("fit-cut-at-start", TOO_LONG));
    assert_eq!(
        logged_when_shown(true),
        [
            "text cut: panel-no-place",
            "text cut: popup-menu-about",
            "popup shown: forecast",
        ]
    );
}

// The Esperanto test catalog alone, whose texts of this page are no longer
// than the English ones, and English itself cut nothing: the popup opened
// by the start option logs only that it was shown.
#[test]
fn a_translation_that_fits_and_english_log_no_cut_text() {
    choose_esperanto(&stand_in_catalogs("fit-cut-none", ""));
    assert_eq!(logged_when_shown(true), ["popup shown: forecast"]);
    crate::i18n::testing::english();
    assert_eq!(logged_when_shown(true), ["popup shown: forecast"]);
}

// A popup opened by a press of the panel button is the user's own, and the
// applet measures nothing then: with the translation that cuts two texts,
// it logs only that the popup was shown.
#[test]
fn a_popup_opened_by_a_press_logs_no_cut_text() {
    choose_esperanto(&stand_in_catalogs("fit-cut-pressed", TOO_LONG));
    assert_eq!(logged_when_shown(false), ["popup shown: forecast"]);
}

/// The forecast page of the recorded Denver forecast with `expansions`
/// open, or, with `error`, the page of a place whose forecast and alerts
/// both failed.
fn denver_view(expansions: popup::Expansions, error: Option<&ProviderError>) -> ForecastView {
    let model = crate::provider::sample_model();
    let zone = popup::place_zone(model.time_zone.as_deref(), None);
    popup::forecast_view(&popup::Inputs {
        model: error.is_none().then_some(&model),
        error,
        zone: &zone,
        alert_error: error,
        expansions,
        ..page_inputs(model.now)
    })
}

/// The forecast page of `view` as the measure lays it out.
fn forecast_shown(view: ForecastView) -> fit::Shown<'static> {
    fit::Shown {
        element: forecast::forecast_page_with(view.clone(), MarkNote::START, 0.0, fit::NO_CAP),
        forecast: Some(view),
    }
}

/// The texts that a language made of `catalogs`, each message taking the
/// widest text that any of them gives it, cuts on the pages of the popup,
/// each named by the catalog that gave it, its message and its page. The
/// pages are those of the measured layout tests: the Denver forecast, with
/// a day pressed, which shows the button back to the next hours, and with
/// an hour selected; the alert cards; a failed forecast; no place; the
/// settings page and the About page.
fn cut_lines(catalogs: &Catalogs) -> Vec<String> {
    // The widest text is judged at the size of most texts of the popup.
    let width: Width = Box::new(|text| forecast::text_width(text, 14, cosmic::font::default()));
    crate::i18n::testing::choose(Box::leak(Box::new(Language::widest(catalogs, width))));
    let denver = tests::denver_page();
    let pressed = popup::Expansions {
        pressed: Some(denver.daily[1].date),
        hour: None,
    };
    let hour = popup::Expansions {
        pressed: None,
        hour: Some(denver.hourly[3].start),
    };
    let model = crate::provider::sample_model();
    let mut cuts = Vec::new();
    let mut add = |page: &str, found: Vec<fit::Cut>| {
        for cut in found {
            cuts.push(format!(
                "text cut: {} {} on the {page} page",
                cut.tag, cut.id
            ));
        }
    };
    let none = popup::Expansions::default();
    add(
        "forecast",
        fit::cut_texts(|| forecast_shown(denver_view(none, None))),
    );
    add(
        "pressed day",
        fit::cut_texts(|| forecast_shown(denver_view(pressed, None))),
    );
    add(
        "selected hour",
        fit::cut_texts(|| forecast_shown(denver_view(hour, None))),
    );
    add(
        "alerts",
        fit::cut_texts(|| forecast_shown(tests::page_with_alerts(Some(&model)))),
    );
    add(
        "failed forecast",
        fit::cut_texts(|| forecast_shown(denver_view(none, Some(&ProviderError::Network)))),
    );
    add("no place", applet_with_no_place().cut_texts(Page::Forecast));
    let (applet, _) = tests::denver_applet();
    add("settings", applet.cut_texts(Page::Settings));
    add("About", applet.cut_texts(Page::About));
    cuts
}

/// Runs `check` in each font family of the tests, and fails at the end
/// with what failed in each, so that one run names every cut text of both
/// families.
fn in_both_families(test: &str, check: impl Fn()) {
    let mut failed = Vec::new();
    for family in &FAMILIES {
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            in_family(family, test, &check);
        }));
        if let Err(panic) = run {
            let text = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
                .unwrap_or_default();
            failed.push(text);
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// One catalog file, handed to the Fluent loader whatever path it asks for.
struct CatalogFile(Vec<u8>);

impl I18nAssets for CatalogFile {
    fn get_files(&self, _file_path: &str) -> Vec<Cow<'_, [u8]>> {
        vec![Cow::Borrowed(&self.0)]
    }

    fn filenames_iter(&self) -> Box<dyn Iterator<Item = String> + '_> {
        Box::new(std::iter::empty())
    }
}

/// One line for each English message that a catalog of `folder` lacks,
/// naming the catalog's tag and the message. The applet shows the English
/// text of a message that a catalog lacks, and the measure of the pages
/// passes that text, so without this a message left out of one language
/// would ship unnoticed. A line that Fluent cannot parse counts as missing,
/// since the applet shows English for it too.
///
/// Also one line for each text of today's high or low that is not one
/// word, a space and the temperature. The popup splits that text at its
/// first space and draws the part before it muted and the rest bold, so a
/// text of another form would show part of its word bold or its value
/// muted.
fn missing_texts(folder: &Path) -> Vec<String> {
    let english = std::fs::read_to_string(crate::testing::data("expected/loc/en.tsv")).unwrap();
    // The first line of the table names its columns.
    let ids: Vec<&str> = english
        .lines()
        .skip(1)
        .filter_map(|line| line.split('\t').next())
        .collect();
    let mut missing = Vec::new();
    for tag in Catalogs::from_folder(folder).tags() {
        let bytes = std::fs::read(folder.join(&tag).join("sundog.ftl")).unwrap();
        let language: LanguageIdentifier = tag.parse().unwrap();
        // The loader's fallback is the catalog itself, so that no other
        // catalog answers for a message that this one lacks.
        let loader = FluentLanguageLoader::new("sundog", language.clone());
        // A catalog that does not load at all, as one that is not UTF-8,
        // lacks every message.
        let loaded = loader
            .load_languages(&CatalogFile(bytes), &[language])
            .is_ok();
        for id in &ids {
            if !loaded || !loader.has(id) {
                missing.push(format!("text missing: {tag} {id}"));
            }
        }
        // Without this, Fluent puts marks around the temperature, and the
        // text would never end with it.
        loader.set_use_isolating(false);
        for id in ["popup-high", "popup-low"] {
            if loaded && loader.has(id) {
                let text = loader.get_args(id, HashMap::from([("temp", RANGE_VALUE)]));
                if !is_word_then_value(&text) {
                    missing.push(format!("text form: {tag} {id}: {text}"));
                }
            }
        }
    }
    missing
}

/// The temperature that the check formats the high and the low with.
const RANGE_VALUE: &str = "52°";

/// Whether `text` is one word, one space and then `RANGE_VALUE`, the form
/// that the popup splits at its first space.
fn is_word_then_value(text: &str) -> bool {
    text.strip_suffix(RANGE_VALUE)
        .and_then(|rest| rest.strip_suffix(' '))
        .is_some_and(|word| !word.is_empty() && !word.contains(char::is_whitespace))
}

// With each message taking the widest text of the translations that ship,
// no text of any page is cut at the popup's least width, in either font
// family, every shipped catalog holds every English message, and each
// text of today's high and low has the form that the popup splits. It reads
// the shipped catalogs, which a contributor's unfinished translation may
// break, so `make lang-fit` runs it and `make check` does not.
#[test]
#[ignore = "make lang-fit runs it"]
fn no_shipped_translation_cuts_a_text_at_the_least_width() {
    let folder = std::env::var_os(CATALOGS_VAR).map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n"),
        PathBuf::from,
    );
    // The pages are measured before a missing message fails the check, so
    // that one run names every text that a translation needs.
    // `in_both_families` measures in a new process for each family, which
    // runs this test again and calls the closure there; that process
    // leaves the messages to this one, or a missing message would be
    // reported as a failure of a font family.
    let measures_here = std::cell::Cell::new(false);
    let measured = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        in_both_families(SHIPPED_CHECK, || {
            measures_here.set(true);
            let cuts = cut_lines(&Catalogs::from_folder(&folder));
            assert!(cuts.is_empty(), "{}", cuts.join("\n"));
        });
    }));
    let missing = if measures_here.get() {
        Vec::new()
    } else {
        missing_texts(&folder)
    };
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    if let Err(panic) = measured {
        std::panic::resume_unwind(panic);
    }
}

/// A new folder `name` laid out as the catalog folder, with the English
/// catalog of the applet and an Esperanto catalog that gives every English
/// message its English text, except the message `left_out`.
fn english_stand_in(name: &str, left_out: Option<&str>) -> PathBuf {
    let folder = crate::testing::scratch(name);
    let english =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n/en/sundog.ftl"))
            .unwrap();
    std::fs::create_dir_all(folder.join("en")).unwrap();
    std::fs::write(folder.join("en/sundog.ftl"), &english).unwrap();
    // Every English message takes one line, so a line with an ID before
    // ` = ` is a whole message; comments and blank lines are left out.
    let text: String = english
        .lines()
        .filter(|line| line.starts_with(|first: char| first.is_ascii_lowercase()))
        .filter(|line| left_out.is_none_or(|id| !line.starts_with(&format!("{id} = "))))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::create_dir_all(folder.join("eo")).unwrap();
    std::fs::write(folder.join("eo/sundog.ftl"), text).unwrap();
    folder
}

/// Runs the check that `make lang-fit` runs on the catalogs of `folder`,
/// in a run of the test binary of its own: whether it passed, and what it
/// printed.
fn shipped_check_on(folder: &Path) -> (bool, String) {
    let binary = std::env::current_exe().expect("the test binary has a path");
    let output = std::process::Command::new(binary)
        .args([
            SHIPPED_CHECK,
            "--exact",
            "--include-ignored",
            "--test-threads=1",
        ])
        .env(CATALOGS_VAR, folder)
        .output()
        .expect("cannot start the test binary");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text)
}

// A stand-in translation with the English text of every message but the
// label of the small badge of the alert icon: the check that `make
// lang-fit` runs fails and names the language and that one message alone,
// with no font family failing, since no text is cut. With the label put
// back, the same check passes, having run its one test.
#[test]
fn the_check_of_the_translations_names_a_message_that_a_translation_lacks() {
    let lacking = english_stand_in("fit-lacking", Some("settings-alert-icon-badge"));
    let (passed, text) = shipped_check_on(&lacking);
    assert!(!passed, "the check passed:\n{text}");
    assert!(!text.contains(" fails in "), "{text}");
    let missing: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("text missing:"))
        .collect();
    assert_eq!(
        missing,
        ["text missing: eo settings-alert-icon-badge"],
        "{text}"
    );
    let whole = english_stand_in("fit-whole", None);
    let (passed, text) = shipped_check_on(&whole);
    assert!(passed, "the check failed:\n{text}");
    assert!(text.contains("1 passed"), "{text}");
}

// A stand-in translation whose high is two words before the temperature
// and whose low puts the temperature first, two texts that the popup would
// split in the wrong place: the check that `make lang-fit` runs fails and
// names the language and both messages, each with its text.
#[test]
fn the_check_of_the_translations_names_a_high_or_low_of_another_form() {
    let folder = stand_in_catalogs(
        "fit-range-form",
        "popup-high = Temp. máx. { $temp }\npopup-low = { $temp } min\n",
    );
    let (passed, text) = shipped_check_on(&folder);
    assert!(!passed, "the check passed:\n{text}");
    let wrong: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("text form:"))
        .collect();
    assert_eq!(
        wrong,
        [
            "text form: eo popup-high: Temp. máx. 52°",
            "text form: eo popup-low: 52° min",
        ],
        "{text}"
    );
}

// A stand-in translation whose text of the button back to the next hours
// is 60 characters, which wraps where the English text takes one line:
// the check that `make lang-fit` runs, handed it in place of the shipped
// catalogs, fails in both font families and names the language and the
// message.
#[test]
fn the_check_of_the_translations_names_a_text_too_long_for_the_popup() {
    let back = "Reiru al la nunaj horoj, kaj montru la venontajn horojn nun!";
    assert_eq!(back.chars().count(), 60);
    let folder = stand_in_catalogs("fit-sixty", &format!("popup-back-to-now = {back}\n"));
    let binary = std::env::current_exe().expect("the test binary has a path");
    let output = std::process::Command::new(binary)
        .args([
            SHIPPED_CHECK,
            "--exact",
            "--include-ignored",
            "--test-threads=1",
        ])
        .env(CATALOGS_VAR, &folder)
        .output()
        .expect("cannot start the test binary");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success(), "the check passed:\n{text}");
    for family in &FAMILIES {
        assert!(
            text.contains(&format!("fails in {}", family.name)),
            "the check passed in {}:\n{text}",
            family.name
        );
    }
    assert!(
        text.contains("text cut: eo popup-back-to-now on the pressed day page"),
        "{text}"
    );
}
