//! Tests of the About page of the open popup: how it is reached and left,
//! what it shows in each recorded case, where its presses go, the links
//! and the copied details.

use super::*;

use super::alert_steps_tests::middle;
use super::settings_tests::{gap_after, padding_of};
use super::test_applet::new_applet;
use super::test_page::{TestPage, card_room, click};
use super::tests::{
    CONTENT_WIDTH, OPENED, accepting_opener, button, denver_applet, layout_in, leaves,
    refusing_opener, run_task, set_wall, test_wall,
};
use crate::about::tests::{NOW, case as about_case, cases, expected};
use crate::test_values::Fields;
use cosmic::Application;
use serde_json::Value;

/// A text that lives as long as the tests, for the build fields of an
/// applet, which hold texts fixed at build time.
fn lasting(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The applet in the state of the recorded case `case`: its build, its
/// list of places and the two keys of the sources, what each provider did,
/// and the last search answered the case's age ago, through the message of
/// its answer. The wall clock ends at the moment of the case.
fn applet_in_case(case: &str) -> Sundog {
    applet_in_case_searched(case, |applet, error| {
        applet.last_search = 7;
        let outcome = error.map_or(Ok(Vec::new()), Err);
        applet.send(Message::Found(7, "Denver".to_owned(), outcome));
    })
}

/// The applet in the state of the recorded case `case`, as
/// `applet_in_case` makes it, except that `answer` gives the applet the
/// answer of its last search, with the wall clock at the moment of that
/// answer and the case's error of the search, if any.
fn applet_in_case_searched(
    case: &str,
    answer: impl FnOnce(&mut Sundog, Option<geocoder::SearchError>),
) -> Sundog {
    let input = about_case(case);
    let refresh = Refresh::with_providers(crate::about::tests::providers(), None);
    let mut applet = new_applet(refresh);
    applet.wall = test_wall;
    let settings = Settings {
        places: input.places.clone(),
        new_place_source: input.new_place_source.clone(),
        alerts_with_other_sources: input.alerts_with_other_sources,
        ..Settings::default()
    };
    // The job that the settings start is never run: the page reads only
    // the settings and what the providers did, which the case sets.
    let _ = applet.refresh.settings_changed(settings, Clocks::read());
    for (index, state) in input.states.into_iter().enumerate() {
        applet.refresh.set_source_state(index, state);
    }
    applet.build = Build {
        version: lasting(input.version),
        package: input.package.map(lasting),
    };
    if let Some(age) = input.search.age_seconds {
        set_wall(NOW.plus(-age));
        answer(&mut applet, input.search.error.clone());
    }
    set_wall(NOW);
    applet
}

// A search through the applet's own search, typed on the settings page,
// that the place search answers with the recorded answer that holds no
// place, 120 s before the moment of the case `no-result`: the About page is
// that case's page, `Last search 2 min ago` with no failure, and the copied
// details hold no text of the search. The settings page alone says that no
// place was found.
#[test]
fn a_search_that_finds_no_place_leaves_only_its_age_on_the_about_page() {
    crate::i18n::testing::english();
    let typed = "Qxzvbnmk";
    let url = crate::testing::v02::recorded("geo/live/no-match").meta["url"].clone();
    let applet = applet_in_case_searched("no-result", |applet, error| {
        assert_eq!(error, None);
        applet.geocoder = geocoder::recorded(Box::new(crate::testing::v02::scenario(&[(
            url.as_str(),
            "geo/live/no-match",
        )])));
        applet.send(Message::Pressed(Rectangle::new(
            cosmic::iced::Point::new(0.0, 0.0),
            Size::new(40.0, 30.0),
        )));
        applet.send(Message::Show(Page::Settings));
        applet.send(Message::SearchInput(typed.to_owned()));
        let answer = applet.search().expect("a search was sent").run();
        applet.send(answer);
        let shown = applet.settings_view();
        assert!(shown.results.is_empty(), "{:?}", shown.results);
        assert!(
            shown
                .search_message
                .as_deref()
                .is_some_and(|m| m.starts_with("No place found")),
            "{:?}",
            shown.search_message
        );
    });
    let got = applet.about_view();
    assert_eq!(got.sources[1].state, "Last search 2 min ago");
    assert!(!got.copy.contains(typed), "{}", got.copy);
    crate::testing::assert_matches_expected(
        &crate::testing::to_json(&got),
        &expected_view("no-result"),
    );
}

/// The expected About page of `case`. The test applets run on the
/// applet's own providers and geocoder, so it is the file's, byte for
/// byte.
fn expected_view(case: &str) -> Value {
    expected(case)["view"].clone()
}

/// The texts written to the clipboard by the effects of `task`, which the
/// test collects in place of the real clipboard.
fn clipboard_writes(task: Task<Message>) -> Vec<String> {
    use cosmic::iced::core::clipboard::Kind;
    use cosmic::iced::futures::StreamExt;
    use cosmic::iced::runtime::{Action, clipboard};

    let Some(stream) = cosmic::iced::runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(
        stream
            .filter_map(|action| async move {
                match action {
                    Action::Clipboard(clipboard::Action::Write {
                        target: Kind::Standard,
                        contents,
                    }) => Some(contents),
                    _ => None,
                }
            })
            .collect(),
    )
}

/// The messages of a press at the middle of each innermost part of the
/// body of the About page that the applet draws now, laid out whole as if
/// scrolled through. The parts of one row, which share its middle line,
/// are told once.
fn presses_of_the_body(applet: &Sundog) -> Vec<String> {
    let body = || -> Element<'static, Message> { about_ui::about_body(applet.about_view()).into() };
    let parts = leaves(&layout_in(body(), CONTENT_WIDTH));
    let mut sent: Vec<(String, i32)> = Vec::new();
    for part in parts {
        let row = part.center_y().round() as i32;
        for message in click(body(), middle(&part)) {
            let message = (format!("{message:?}"), row);
            if sent.last() != Some(&message) {
                sent.push(message);
            }
        }
    }
    sent.into_iter().map(|(message, _)| message).collect()
}

// The entry `About Sundog` of the menu shows the About page in the popup,
// with the top row of the settings page under the title `About`: a press
// on `Back` there shows the forecast page again, and opens nothing else.
#[test]
fn the_menu_entry_shows_the_about_page_and_back_leaves_it() {
    let (mut applet, _) = denver_applet();
    applet.send(Message::Pressed(button()));
    let entry = popup::MENU
        .iter()
        .find(|(_, page)| *page == Page::About)
        .unwrap();
    applet.send(Message::Show(entry.1));
    assert_eq!(
        applet.popup.surface().map(|open| open.page),
        Some(Page::About)
    );

    let about = leaves(&layout_in(applet.popup_content(Page::About), CONTENT_WIDTH));
    let settings = leaves(&layout_in(
        applet.popup_content(Page::Settings),
        CONTENT_WIDTH,
    ));
    // The glyph and the text of `Back`, then the title and the divider: the
    // same places as on the settings page, the title's width apart.
    assert_eq!(about[..2], settings[..2]);
    assert_eq!(about[2].position(), settings[2].position());
    assert_eq!(about[3], settings[3]);

    let sent = click(applet.popup_content(Page::About), middle(&about[1]));
    assert!(
        matches!(sent.as_slice(), [Message::Show(Page::Forecast)]),
        "{sent:?}"
    );
    applet.send(sent.into_iter().next().unwrap());
    assert_eq!(
        applet.popup.surface().map(|open| open.page),
        Some(Page::Forecast)
    );
}

// Each recorded case is set up on an applet with the applet's own
// providers and place search: the case's build, its places, its source
// for new places and its switch for the alerts of other sources, the
// state of each provider as the case gives it, and the answer of its last
// search the case's age ago. No forecast is played. The whole About page
// then equals the page of the case's file field by field: the title,
// version, summary and facts, one row for each provider in use and the
// row of the place search, and the links. Since the providers are the
// real ones, this test cannot tell a service name written into the page
// from one that a provider gives; the name check under tests/, which
// reads every source file outside the provider layer, catches that.
#[test]
fn the_about_page_of_each_case_comes_from_the_applet_state() {
    crate::i18n::testing::english();
    for case in cases().iter().map(String::as_str) {
        let applet = applet_in_case(case);
        let got = crate::testing::to_json(&applet.about_view());
        crate::testing::assert_matches_expected(&got, &expected_view(case));
    }
}

// The About page has no app icon: of the parts it draws, in each case, no
// part is a square larger than a glyph, as an icon of the app would be.
#[test]
fn the_about_page_shows_no_app_icon() {
    for case in cases().iter().map(String::as_str) {
        let mut applet = applet_in_case(case);
        applet.send(Message::Pressed(button()));
        applet.send(Message::Show(Page::About));
        let parts = leaves(&layout_in(applet.popup_content(Page::About), CONTENT_WIDTH));
        assert!(parts.len() > 20, "{case}: {}", parts.len());
        for part in parts {
            let square = (part.width - part.height).abs() < 1.0;
            assert!(!(square && part.width > 20.0), "{case}: {part:?}");
        }
    }
}

// The presses of the drawn body, from top to bottom: the four links with
// their addresses in the order of the card, then `Copy details`. No other
// part of the body takes a press; the way back is in the top row.
#[test]
fn the_page_sends_the_four_links_and_copy_details() {
    let mut applet = applet_in_case("source-dev-waiting");
    applet.send(Message::Pressed(button()));
    applet.send(Message::Show(Page::About));
    let view = expected_view("source-dev-waiting");
    let mut wanted = Vec::new();
    for link in view.list("links") {
        wanted.push(format!(
            "{:?}",
            Message::OpenLink(link[1].as_str().unwrap().to_owned())
        ));
    }
    wanted.push(format!("{:?}", Message::CopyDetails));
    assert_eq!(presses_of_the_body(&applet), wanted);
}

/// The messages of a press at each point of a fine grid over each
/// innermost part of the body of the About page that the applet draws
/// now, laid out whole as if scrolled through: each message once for each
/// row that sends it, in the order of the first press that sent it, so two
/// rows with the same address both count. Unlike `presses_of_the_body`, it
/// finds a link that is only a part of a line of text.
fn swept_presses(applet: &Sundog) -> Vec<String> {
    let body = || -> Element<'static, Message> { about_ui::about_body(applet.about_view()).into() };
    let parts = leaves(&layout_in(body(), CONTENT_WIDTH));
    let mut page = TestPage::new(body(), card_room());
    let mut sent: Vec<(String, i32)> = Vec::new();
    for part in parts {
        let row = part.center_y().round() as i32;
        for message in page.sweep(part) {
            let message = (format!("{message:?}"), row);
            if !sent.contains(&message) {
                sent.push(message);
            }
        }
    }
    sent.into_iter().map(|(message, _)| message).collect()
}

/// The messages that the About page of `case` is expected to send, from
/// top to bottom: the links in the credit lines of the data sources, in
/// the order of the rows and of the line, then the four links of the card
/// `Links`, then `Copy details`.
fn expected_presses(case: &str) -> Vec<String> {
    let view = expected_view(case);
    let open = |address: &Value| {
        format!(
            "{:?}",
            Message::OpenLink(address.as_str().unwrap().to_owned())
        )
    };
    let mut wanted = Vec::new();
    for source in view.list("sources") {
        for link in source.list("links") {
            wanted.push(open(&link[1]));
        }
    }
    for link in view.list("links") {
        wanted.push(open(&link[1]));
    }
    wanted.push(format!("{:?}", Message::CopyDetails));
    wanted
}

// Pressed all over, the drawn About page of each recorded case sends the
// links of its expected file and nothing else: in a case with the second
// forecast service in use, the credit to the service and `CC BY 4.0`
// inside the credit line of its row, each with its own address, before
// the four links of the card `Links` and `Copy details`. The credit lines
// of the first service and of the place search send nothing, and a case
// with no row of the second service sends only the card's links and the
// copy. The test names no service, as no file of the page does; the
// texts and addresses come from the expected files.
#[test]
fn the_page_sends_the_links_of_the_credit_lines_and_of_the_card() {
    let mut with_credit_links = 0;
    for case in cases().iter().map(String::as_str) {
        let applet = applet_in_case(case);
        let wanted = expected_presses(case);
        if wanted.len() > 5 {
            with_credit_links += 1;
        }
        assert_eq!(swept_presses(&applet), wanted, "{case}");
    }
    assert!(with_credit_links > 0, "no case has a link in a credit line");
}

// The credit line of the second forecast service is drawn as one
// paragraph of parts: its text whole and in order, the credit to the
// service and `CC BY 4.0` each a part of its own with its address, in the
// accent colour and underlined, and the text between and after them
// plain, so that it keeps the muted colour of the line. A credit line with
// no link, as that of the first service, is one plain part.
#[test]
fn a_credit_line_draws_its_links_in_the_accent_colour_and_underlined() {
    let accent = Color::from_rgb(0.1, 0.5, 0.9);
    let view = applet_in_case("sources-mock").about_view();
    let mut linked = 0;
    for source in &view.sources {
        let spans = about_ui::credit_spans(source, accent);
        let text: String = spans.iter().map(|span| span.text.as_ref()).collect();
        assert_eq!(text, source.attribution, "{}", source.title);
        let links: Vec<(String, &str)> = spans
            .iter()
            .filter_map(|span| span.link.map(|address| (span.text.to_string(), address)))
            .collect();
        assert_eq!(links, source.links, "{}", source.title);
        for span in &spans {
            if span.link.is_some() {
                linked += 1;
                assert_eq!(span.color, Some(accent), "{:?}", span.text);
                assert!(span.underline, "{:?}", span.text);
            } else {
                assert_eq!(span.color, None, "{:?}", span.text);
                assert!(!span.underline, "{:?}", span.text);
            }
        }
        if source.links.is_empty() {
            assert_eq!(spans.len(), 1, "{}", source.title);
        }
    }
    assert_eq!(linked, 2);
}

// The credit line is cut at its links only: a link inside the line gives
// the text before it, the link and the text after it; a link at the start
// gives no empty part; and a link whose text is not in the line is left
// out, so the line is still drawn whole, once.
#[test]
fn a_credit_line_is_cut_at_its_links() {
    assert_eq!(
        about_ui::credit_parts(
            "Data by Here, under the licence.",
            &[("Here", "a"), ("licence", "b")]
        ),
        [
            ("Data by ", None),
            ("Here", Some("a")),
            (", under the ", None),
            ("licence", Some("b")),
            (".", None),
        ]
    );
    assert_eq!(
        about_ui::credit_parts("Here it is", &[("Here", "a")]),
        [("Here", Some("a")), (" it is", None)]
    );
    assert_eq!(
        about_ui::credit_parts("No link here.", &[("Gone", "a")]),
        [("No link here.", None)]
    );
    assert_eq!(about_ui::credit_parts("Plain.", &[]), [("Plain.", None)]);
}

/// Opens the popup on the About page of `case`, presses the drawn credit
/// link of `address`, and runs the task the press gave, with `opener` as
/// the applet's opener. Gives the applet, the addresses the opener was
/// asked for before the task ran and after it, and the lines that the
/// answer of the opener logged.
fn press_credit_link(
    case: &str,
    address: &str,
    opener: links::Opener,
) -> (Sundog, Vec<String>, Vec<String>, Vec<String>) {
    let mut applet = applet_in_case(case);
    applet.opener = opener;
    applet.send(Message::Pressed(button()));
    applet.send(Message::Show(Page::About));
    let press = Message::OpenLink(address.to_owned());
    assert!(
        swept_presses(&applet).contains(&format!("{press:?}")),
        "the page draws no link to {address}"
    );
    OPENED.with(|opened| opened.borrow_mut().clear());
    let task = applet.update(press);
    let before = OPENED.with(|opened| opened.borrow().clone());
    let messages = run_task(task);
    let after = OPENED.with(|opened| opened.borrow().clone());
    let _ = crate::take_logged();
    for (_, message) in messages {
        applet.send(message);
    }
    (applet, before, after, crate::take_logged())
}

// A press on each of the two links of the credit line of the second
// forecast service, the credit to the service and `CC BY 4.0`, closes the
// popup at once and hands the address of the case's expected file to the
// opener in a task of its own; for `CC BY 4.0` it is the licence's own
// page, not the licence page of the service. An opener that hands the
// address on logs nothing.
#[test]
fn a_press_on_a_credit_link_closes_the_popup_and_opens_it_in_the_background() {
    let view = expected_view("sources-mock");
    let row = view
        .list("sources")
        .iter()
        .find(|source| !source.list("links").is_empty())
        .unwrap();
    let mut pressed = Vec::new();
    for link in row.list("links") {
        let (text, address) = (link[0].as_str().unwrap(), link[1].as_str().unwrap());
        let (applet, before, after, logged) =
            press_credit_link("sources-mock", address, accepting_opener);
        assert!(
            applet.popup.opening().is_none(),
            "{text}: the popup is closed"
        );
        assert!(before.is_empty(), "{text}: {before:?}");
        assert_eq!(after, [address], "{text}");
        assert!(logged.is_empty(), "{text}: {logged:?}");
        pressed.push((text.to_owned(), address.to_owned()));
    }
    assert_eq!(pressed.len(), 2, "{pressed:?}");
    assert_eq!(
        pressed[1],
        (
            "CC BY 4.0".to_owned(),
            "https://creativecommons.org/licenses/by/4.0/".to_owned()
        )
    );
}

// An opener that fails on a credit link, as with no portal, gives one line
// in the log with the address and what went wrong, and the popup stays
// closed; no other opener is tried.
#[test]
fn a_failed_opener_of_a_credit_link_logs_one_line_and_the_popup_still_closes() {
    let address = "https://creativecommons.org/licenses/by/4.0/";
    let (applet, _, after, logged) =
        press_credit_link("sources-mock-switch-off", address, refusing_opener);
    assert_eq!(after, [address]);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].contains(address), "{logged:?}");
    assert!(logged[0].contains("no portal in the tests"), "{logged:?}");
    assert!(applet.popup.opening().is_none());
}

// The notices link of each case points at `THIRD-PARTY.md`, the file of
// the notices that the product holds at its root.
#[test]
fn the_notices_link_points_at_the_file_of_the_notices() {
    crate::i18n::testing::english();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(root.join("THIRD-PARTY.md").is_file());
    for case in cases().iter().map(String::as_str) {
        let view = applet_in_case(case).about_view();
        let (label, address) = &view.links[3];
        assert_eq!(*label, "Third-party notices");
        assert!(address.ends_with("/THIRD-PARTY.md"), "{case}: {address}");
    }
}

/// Opens the popup on the About page of `applet` and presses the link of
/// `address`, then runs the task the press gave. Gives the addresses the
/// opener was asked for before the task ran, after it ran, and the lines
/// that the answer of the opener logged.
fn press_link(applet: &mut Sundog, address: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    applet.send(Message::Pressed(button()));
    applet.send(Message::Show(Page::About));
    OPENED.with(|opened| opened.borrow_mut().clear());
    let task = applet.update(Message::OpenLink(address.to_owned()));
    assert!(
        applet.popup.opening().is_none(),
        "the popup is closed by the press"
    );
    let before = OPENED.with(|opened| opened.borrow().clone());
    let messages = run_task(task);
    let after = OPENED.with(|opened| opened.borrow().clone());
    let _ = crate::take_logged();
    for (_, message) in messages {
        applet.send(message);
    }
    (before, after, crate::take_logged())
}

// A press on a link closes the popup at once and hands the address to the
// opener in a task of its own: the opener is not called while the press
// is handled, only when the task runs. An opener that hands the address
// on logs nothing.
#[test]
fn a_press_on_a_link_closes_the_popup_and_opens_it_in_the_background() {
    let address = "https://github.com/elalonde/sundog/issues";
    let mut applet = applet_in_case("flatpak-in-use");
    applet.opener = accepting_opener;
    let (before, after, logged) = press_link(&mut applet, address);
    assert!(before.is_empty(), "{before:?}");
    assert_eq!(after, [address]);
    assert!(logged.is_empty(), "{logged:?}");
    assert!(applet.popup.opening().is_none());
}

// An opener that fails, as with no portal, gives one line in the log with
// the address and what went wrong, and the popup stays closed; no other
// opener is tried.
#[test]
fn a_failed_opener_logs_one_line_and_the_popup_still_closes() {
    let address = "https://github.com/elalonde/sundog/blob/0.2/THIRD-PARTY.md";
    let mut applet = applet_in_case("source-dev-waiting");
    let (_, after, logged) = press_link(&mut applet, address);
    assert_eq!(after, [address]);
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].contains(address), "{logged:?}");
    assert!(logged[0].contains("no portal in the tests"), "{logged:?}");
    assert!(applet.popup.opening().is_none());
}

// A press on `Copy details`, in each recorded case, writes the copied text
// of the expected file to the clipboard, byte for byte, and only that: the
// dot of a state line written as a comma, the place, the coordinates and
// the host left out. The popup stays open.
#[test]
fn copy_details_writes_the_text_of_each_case_to_the_clipboard() {
    for case in cases().iter().map(String::as_str) {
        let mut applet = applet_in_case(case);
        applet.send(Message::Pressed(button()));
        applet.send(Message::Show(Page::About));
        let sent = click(
            about_ui::copy_button(),
            middle(&leaves(&layout_in(about_ui::copy_button(), CONTENT_WIDTH))[0]),
        );
        assert!(
            matches!(sent.as_slice(), [Message::CopyDetails]),
            "{sent:?}"
        );
        let task = applet.update(Message::CopyDetails);
        let wanted = expected_view(case).text("copy").to_owned();
        assert_eq!(clipboard_writes(task), [wanted], "{case}");
        assert!(applet.popup.opening().is_some(), "{case}");
    }
}

// The About page of each recorded case is measured part by part without
// drawing it. With no alert, the title `Sundog` sits 24 px under the top
// row's divider: the 12 px under the divider and 12 px of its own. The
// title, the version line and the summary are 4 px apart, with 16 px
// under the summary before the card of facts. The titles `Data sources`
// and `Links` have the room of a settings group title, 24 px above, 8 px
// under and 4 px in at both sides. Every row of the three cards is padded
// 12 px at the top and the bottom and 16 px at both sides, and a label
// stands 16 px from its value. The lines of a data source are 4 px apart,
// and the dot of a working source is 4 px before its state. The copy
// button sits 16 px under the last card, is padded 12 px all round, and
// has its glyph 4 px from its text. Every mismatch is listed at once, so
// that a change of the spacing shows all it moves.
#[test]
fn the_about_page_and_its_rows_have_the_room_of_the_spacing_scale() {
    use cosmic::iced::core::layout::Node;

    let mut wrong = Vec::new();
    let mut check = |what: String, got: f32, want: f32| {
        if (got - want).abs() > 0.01 {
            wrong.push(format!("{what}: {got}, not {want}"));
        }
    };
    let mut dots = 0;
    for case in cases().iter().map(String::as_str) {
        let applet = applet_in_case(case);

        let frame = layout_in(about_ui::about_page(applet.about_view()), CONTENT_WIDTH);
        let drawn = leaves(&frame);
        // The top row holds the glyph of `Back`, its word and the page's
        // title; the divider is the next part, and the title of the body
        // the one after it.
        check(
            format!("{case}: divider to the title"),
            gap_after(drawn[3], drawn[4], false),
            24.0,
        );

        let body = layout_in(
            about_ui::about_body(applet.about_view()).into(),
            CONTENT_WIDTH,
        );
        let parts = body.children();
        assert_eq!(parts.len(), 7, "{case}");

        let [above, _, under, _] = padding_of(&parts[0]);
        check(format!("{case}: above the title"), above, 12.0);
        check(format!("{case}: under the summary"), under, 16.0);
        let lines = parts[0].children()[0].children();
        for n in 1..3 {
            check(
                format!("{case}: heading line {n} to the one before"),
                gap_after(lines[n - 1].bounds(), lines[n].bounds(), false),
                4.0,
            );
        }

        for (index, title) in [(2, "Data sources"), (4, "Links")] {
            let [above, _, under, left] = padding_of(&parts[index]);
            check(format!("{case}: above {title}"), above, 24.0);
            check(format!("{case}: under {title}"), under, 8.0);
            check(format!("{case}: {title} in at the left"), left, 4.0);
            // The title's box is as wide as its text, so the room at its
            // right is the rest of the line and is read from the constant.
            check(
                format!("{case}: {title} in at the right"),
                about_ui::CARD_TITLE_PADDING[1],
                4.0,
            );
        }

        for (index, card) in [(1, "facts"), (3, "sources"), (5, "links")] {
            let rows: Vec<&Node> = parts[index].children()[0]
                .children()
                .iter()
                .step_by(2)
                .collect();
            for (n, row) in rows.into_iter().enumerate() {
                let [top, right, bottom, left] = padding_of(row);
                check(format!("{case}: {card} row {n} top"), top, 12.0);
                check(format!("{case}: {card} row {n} bottom"), bottom, 12.0);
                check(format!("{case}: {card} row {n} left"), left, 16.0);
                check(format!("{case}: {card} row {n} right"), right, 16.0);
                let items = row.children()[0].children();
                if card == "links" {
                    continue;
                }
                check(
                    format!("{case}: {card} row {n} label to value"),
                    gap_after(items[0].bounds(), items[1].bounds(), true),
                    16.0,
                );
                if card == "sources" {
                    let lines = items[1].children();
                    for line in 1..3 {
                        check(
                            format!("{case}: source {n} line {line} to the one before"),
                            gap_after(lines[line - 1].bounds(), lines[line].bounds(), false),
                            4.0,
                        );
                    }
                    if applet.about_view().sources[n].ok {
                        dots += 1;
                        let state = lines[1].children();
                        check(
                            format!("{case}: source {n} dot to its state"),
                            gap_after(state[0].bounds(), state[1].bounds(), true),
                            4.0,
                        );
                    }
                }
            }
        }

        let copy = &parts[6];
        check(
            format!("{case}: above Copy details"),
            padding_of(copy)[0],
            16.0,
        );
        let button = &copy.children()[0];
        // The glyph and the text are only as wide as they are, so the room
        // at the button's right is the rest of the line and is read from
        // the constant.
        let [top, _, bottom, left] = padding_of(button);
        let right = about_ui::COPY_PADDING[1];
        for (side, room) in [
            ("top", top),
            ("right", right),
            ("bottom", bottom),
            ("left", left),
        ] {
            check(format!("{case}: Copy details padding {side}"), room, 12.0);
        }
        let inside = button.children()[0].children();
        check(
            format!("{case}: Copy details glyph to text"),
            gap_after(inside[0].bounds(), inside[1].bounds(), true),
            4.0,
        );
    }
    assert!(dots > 0, "no case has a working source with its dot");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
