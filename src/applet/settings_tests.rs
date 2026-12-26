//! Tests of the settings page: its groups and their look, My places and
//! each action on it, the place search and the choice of a result, typed
//! coordinates, the choices of units, formats, refresh, the alert mark and
//! the alert icon, and how a new place or setting is applied, written and
//! shown on the other pages.

use super::*;

use super::test_applet::{new_applet, settled_applet};
use super::tests::{
    CONTENT_WIDTH, button, close_surface, delete_key_files, layout_in, leaves, popup_layout,
    run_task, settings_files, start_watch, watched,
};
use crate::config::{CurrentWrite, PlaceEntry};
use crate::refresh::tests::{Counting, denver_settings};
use crate::test_inputs::alerts_of;
use crate::test_places::{denver, entry, leadville, list_value, settings_listing, start_of};
use crate::test_provider::Gate;
use crate::test_values::Fields;
use crate::units::Unit;
use crate::window::POPUP_MAX_HEIGHT;
use cosmic::Application;
use std::collections::{BTreeMap, BTreeSet};

/// The URL of the search that a recorded answer answers.
fn search_url(file: &str) -> String {
    crate::testing::v02::recorded(file).meta["url"].clone()
}

/// The applet with `settings` applied and no job running, whose rounds
/// are counted, and whose geocoder serves `pairs`, read through the
/// overlay of 0.2.
fn applet_with(settings: Settings, pairs: &[(&str, &str)]) -> Sundog {
    let mut applet = applet_showing(crate::provider::sample_model(), settings);
    applet.geocoder = geocoder::recorded(Box::new(crate::testing::v02::scenario(pairs)));
    applet
}

/// The applet of `applet_with` whose geocoder answers one search: the
/// recorded search for Denver.
fn applet_answering_denver(settings: Settings) -> Sundog {
    let denver = search_url("geo/live/denver");
    applet_with(settings, &[(denver.as_str(), "geo/live/denver")])
}

/// A full list of My places: ten places named `Place 0` to `Place 9`, each
/// made by `place` from its name and its number.
pub(super) fn ten_places(place: impl Fn(&str, f64) -> PlaceEntry) -> Vec<PlaceEntry> {
    (0..10_u8)
        .map(|n| place(&format!("Place {n}"), f64::from(n)))
        .collect()
}

/// A search result with no fields of its own but `name`, `label` and the
/// coordinates, as the result lists of the tests need it.
pub(super) fn found_at(
    name: &str,
    label: &str,
    latitude: f64,
    longitude: f64,
) -> geocoder::GeoResult {
    geocoder::GeoResult {
        id: None,
        name: name.to_owned(),
        latitude,
        longitude,
        admin1: None,
        country: None,
        country_code: None,
        timezone: None,
        label: label.to_owned(),
        place: String::new(),
    }
}

/// The applet with `settings` applied and no job running, whose rounds are
/// counted and give `model`.
fn applet_showing(model: crate::provider::Forecast, settings: Settings) -> Sundog {
    // The tests of this file compare the page's texts with English, so the
    // locale of the account that runs them must not choose another language.
    crate::i18n::testing::english();
    settled_applet(model, settings)
}

/// Lists `results` on the open settings page as the answer of a search, as
/// a test needs to press a result of its own. The search is sent as `Search`
/// sends it, for the text in the field, or for the first result's label when
/// the field holds too little to search; its answer arrives as the task of
/// the search would bring it.
pub(super) fn show_results(applet: &mut Sundog, results: Vec<geocoder::GeoResult>) {
    let mut text = applet.settings_view().search_field;
    if page::search_text(&text).is_err() {
        text = results.first().map(|r| r.label.clone()).unwrap_or_default();
        applet.send(Message::SearchInput(text.clone()));
    }
    applet.send(Message::Search);
    applet.send(Message::Found(applet.last_search, text, Ok(results)));
}

// With the Esperanto test catalog chosen, the settings page draws its title
// and the About page its title from their messages, `Agordoj` and `Pri`,
// and the menu of the forecast page names the About page `Pri Sundog`.
// A label written into a view in English would still show `Settings`,
// `About` or `About Sundog` here.
#[test]
fn the_page_titles_and_the_about_entry_come_from_their_messages() {
    let mut applet = applet_with(denver_settings(), &[]);
    crate::i18n::testing::esperanto();
    applet.open_page(Page::Settings);
    let drawn = |page| -> Vec<String> {
        super::test_page::texts_at(applet.popup_content(page), Size::new(360.0, 4000.0))
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    };
    let settings = drawn(Page::Settings);
    assert!(settings.contains(&"Agordoj".to_owned()), "{settings:?}");
    let about = drawn(Page::About);
    assert!(about.contains(&"Pri".to_owned()), "{about:?}");
    let forecast = drawn(Page::Forecast);
    assert!(forecast.contains(&"Pri Sundog".to_owned()), "{forecast:?}");
}

/// Sends a search of `typed` and gives the job that runs it.
fn search_for(applet: &mut Sundog, typed: &str) -> SearchJob {
    applet.send(Message::SearchInput(typed.to_owned()));
    applet.search().expect("a search was sent")
}

/// The six groups of the settings page, in order.
const GROUPS: [&str; 6] = [
    "My places",
    "Add a place",
    "Units and formats",
    "Refresh",
    "Alerts",
    "Defaults",
];

// The menu entry `Settings` shows the settings page with its six groups
// in order, and `Back` shows the forecast page. With a named place set,
// My places has that place as its one row, marked as current, with its
// coordinates and ` · current place` on its second line; with no place
// no row is marked and the empty list shows its note. The credit line of
// the search is shown on the page. Typed texts and a search message are
// gone once the popup closes, by Escape, by a press or by the compositor.
#[test]
fn the_settings_page_shows_its_groups_and_marks_the_current_place() {
    let named = Settings {
        place_name: Some("Home".to_owned()),
        ..denver_settings()
    };
    let mut applet = applet_with(named, &[]);
    applet.open_page(Page::Settings);
    let shown = applet.settings_view();
    assert_eq!(shown.groups, GROUPS);
    assert_eq!(
        shown.places,
        [crate::places::Row {
            title: "Home".to_owned(),
            subtitle: "39.74, -104.99 \u{b7} current place".to_owned(),
            current: true,
        }]
    );
    assert_eq!(shown.places_note, None);
    assert_eq!(shown.coordinates_field, "");
    assert_eq!(shown.attribution, applet.geocoder.attribution());
    assert!(shown.attribution.ends_with("(CC BY 4.0)"));
    assert_eq!(shown.search_message, None);

    applet.send(Message::Show(Page::Forecast));
    assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Forecast));

    // A list whose places are all elsewhere marks none of them.
    let listed = Settings {
        places: vec![leadville()],
        ..Settings::default()
    };
    let mut nowhere = applet_with(listed, &[]);
    nowhere.open_page(Page::Settings);
    let shown = nowhere.settings_view();
    assert_eq!(shown.places.len(), 1);
    assert!(!shown.places[0].current);
    assert_eq!(shown.places[0].subtitle, "39.25, -106.29");

    let mut empty = applet_with(Settings::default(), &[]);
    empty.open_page(Page::Settings);
    let shown = empty.settings_view();
    assert_eq!(shown.places, []);
    assert_eq!(shown.places_note, Some(crate::places::EMPTY));
    assert_eq!(shown.coordinates_field, "");

    // Typed texts and a message, then a close and a reopening, for each
    // way the popup closes: Escape, a press of the panel button, and the
    // compositor ending the popup after a click outside it.
    for close in Close::ALL {
        applet.send(Message::Show(Page::Settings));
        applet.send(Message::SearchInput("D".to_owned()));
        applet.send(Message::CoordinatesInput("1, 2".to_owned()));
        applet.send(Message::Search);
        assert_eq!(
            applet.settings_view().search_message.as_deref(),
            Some(page::TOO_SHORT)
        );
        close.apply(&mut applet);
        assert!(applet.popup.opening().is_none(), "{close:?}");
        applet.open_page(Page::Settings);
        let shown = applet.settings_view();
        assert_eq!(shown.search_field, "", "{close:?}");
        assert_eq!(shown.search_message, None, "{close:?}");
        assert_eq!(shown.coordinates_field, "", "{close:?}");
    }
}

/// The ways the open popup closes.
#[derive(Clone, Copy, Debug)]
enum Close {
    Escape,
    Press,
    Compositor,
}

impl Close {
    const ALL: [Close; 3] = [Close::Escape, Close::Press, Close::Compositor];

    /// Closes the open popup this way.
    fn apply(self, applet: &mut Sundog) {
        let id = applet.popup.surface().expect("the popup is open").id;
        match self {
            Close::Escape => {
                applet.send(Message::Escape(id));
            }
            Close::Press => {
                applet.send(Message::Pressed(Rectangle::default()));
            }
            Close::Compositor => close_surface(applet, id),
        }
    }
}

// `Denver` with the recorded Denver answer lists its 10 results in the
// order of the answer, each with its label and place text. Choosing the
// first applies the name `Denver, Colorado, United States` with the
// coordinates as received, in one change that starts one round; the list
// and the search field are cleared and the page shows the new place. The
// task of the choice writes that place to the files.
#[test]
fn a_chosen_result_becomes_the_place_with_its_name() {
    let mut applet = applet_answering_denver(denver_settings());
    applet.open_page(Page::Settings);
    let search = search_for(&mut applet, "Denver");
    assert_eq!(
        applet.settings_view().search_message.as_deref(),
        Some(geocoder::SEARCHING)
    );
    applet.send(search.run());

    let want = crate::testing::v02::expected("expected/geo/outcomes/denver.json");
    let want: Vec<(String, String)> = want
        .list("results")
        .iter()
        .map(|r| (r.text("label").to_owned(), r.text("place").to_owned()))
        .collect();
    let shown = applet.settings_view();
    assert_eq!(shown.results.len(), 10);
    assert_eq!(shown.results, want);
    assert_eq!(shown.search_message, None);

    let task = applet.update(Message::Choose(0));
    assert!(!applet.refresh.idle(), "the new place started no round");
    let settings = applet.settings_in_force();
    assert_eq!(settings.latitude, Some(39.73915));
    assert_eq!(settings.longitude, Some(-104.9847));
    let shown = applet.settings_view();
    assert_eq!(shown.results, []);
    assert_eq!(shown.search_field, "");
    assert_eq!(shown.search_message, None);
    let current: Vec<_> = shown.places.iter().filter(|r| r.current).collect();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].title, "Denver, Colorado, United States");
    assert_eq!(current[0].subtitle, "39.74, -104.98 \u{b7} current place");
    assert_eq!(shown.coordinates_field, "");
    assert_eq!(
        applet.forecast_view().header.place,
        "Denver, Colorado, United States"
    );

    // The task that the choice returned writes the place to the files and
    // runs the one round of the new place.
    let sent = run_task(task);
    assert_eq!(rounds_in(&sent), 1);
    let written = written(&applet);
    assert_eq!(written.latitude, Some(39.73915));
    assert_eq!(written.longitude, Some(-104.9847));
    assert_eq!(
        written.place_name(),
        Some("Denver, Colorado, United States")
    );
}

/// The press on the row at `index` of My places as the settings page
/// draws it now: with the row's place text, or with none past the last
/// row.
pub(super) fn choose_row(applet: &Sundog, index: usize) -> Message {
    Message::ChoosePlace(index, drawn_text(applet, index))
}

/// The press on the delete button of the row at `index`, as for
/// `choose_row`.
pub(super) fn remove_row(applet: &Sundog, index: usize) -> Message {
    Message::RemovePlace(index, drawn_text(applet, index))
}

fn drawn_text(applet: &Sundog, index: usize) -> Option<String> {
    applet
        .settings_view()
        .place_texts
        .get(index)
        .cloned()
        .flatten()
}

/// The settings as the files of the applet's config folder hold them.
fn written(applet: &Sundog) -> Settings {
    Settings::read(&settings_files(applet)).0
}

/// How many rounds ended among the messages that a task sent.
fn rounds_in(sent: &[(Duration, Message)]) -> usize {
    sent.iter()
        .filter(|(_, message)| matches!(message, Message::Done(_)))
        .count()
}

// Two searches sent in a row: whatever order their answers arrive in,
// only the answer of the second is shown, and the first is dropped. An
// answer that arrives after the popup closed, by a press or by the
// compositor, is dropped too.
#[test]
fn only_the_last_search_is_shown() {
    let (denver, paris) = (search_url("geo/live/denver"), search_url("geo/live/paris"));
    let pairs = [
        (denver.as_str(), "geo/live/denver"),
        (paris.as_str(), "geo/live/paris"),
    ];
    for second_first in [false, true] {
        let mut applet = applet_with(denver_settings(), &pairs);
        applet.open_page(Page::Settings);
        let first = search_for(&mut applet, "Denver").run();
        let second = search_for(&mut applet, "Paris").run();
        let answers = if second_first {
            [second, first]
        } else {
            [first, second]
        };
        for answer in answers {
            applet.send(answer);
        }
        let shown = applet.settings_view();
        assert!(
            shown.results[0].0.starts_with("Paris"),
            "{second_first}: {:?}",
            shown.results[0]
        );
    }

    for close in [Close::Press, Close::Compositor] {
        let mut applet = applet_with(denver_settings(), &pairs);
        applet.open_page(Page::Settings);
        let late = search_for(&mut applet, "Denver").run();
        close.apply(&mut applet);
        applet.open_page(Page::Settings);
        applet.send(late);
        let shown = applet.settings_view();
        assert_eq!(shown.results, [], "{close:?}");
        assert_eq!(shown.search_message, None, "{close:?}");
    }
}

/// The state line of the place search on the About page.
fn search_line(applet: &Sundog) -> String {
    applet.about_view().sources[1].state.clone()
}

// A search sent, then a text too short to search, which sends nothing,
// before the first answer arrives: the About page still takes that answer
// and says `Last search just now`, since it is the answer of the last
// search that went out. An answer that finds no place is an answer too:
// the settings page says no place was found, and the About page gives the
// age of that search and not a failure.
#[test]
fn the_about_page_keeps_the_answer_of_the_last_search_sent() {
    let denver = search_url("geo/live/denver");
    let none = search_url("geo/live/no-match");
    let pairs = [
        (denver.as_str(), "geo/live/denver"),
        (none.as_str(), "geo/live/no-match"),
    ];
    let mut applet = applet_with(denver_settings(), &pairs);
    applet.open_page(Page::Settings);
    assert_eq!(search_line(&applet), "No search since start");
    let held = search_for(&mut applet, "Denver").run();
    applet.send(Message::SearchInput("D".to_owned()));
    assert!(applet.search().is_none(), "a one-letter text is searched");
    applet.send(held);
    assert_eq!(search_line(&applet), "Last search just now");

    let mut applet = applet_with(denver_settings(), &pairs);
    applet.open_page(Page::Settings);
    let answer = search_for(&mut applet, "Qxzvbnmk").run();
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
    assert_eq!(search_line(&applet), "Last search just now");
    assert!(applet.about_view().sources[1].ok);
}

// With a place search whose requests are held until the test lets them
// go, sending a search and drawing the page end while the search is still
// held: the request runs off the update, which only shows `Searching…`.
// An update that waited for the answer could not end, and the held search
// tells the test of the request at once. The applet runs on a thread of
// its own, so that an update that waits on anything else fails the test
// after 30 s instead of hanging it. Nothing is timed, so that a slow host
// fails nothing.
#[test]
fn sending_a_search_never_waits() {
    enum Seen {
        Asked(String),
        Ended(Option<String>),
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    let told = sender.clone();
    let gate = Gate::new(move |url| {
        let _ = told.send(Seen::Asked(url.to_owned()));
    });
    let held = gate.clone();
    std::thread::spawn(move || {
        let mut applet = applet_with(denver_settings(), &[]);
        applet.geocoder = geocoder::recorded(Box::new(held));
        applet.open_page(Page::Settings);
        applet.send(Message::SearchInput("Denver".to_owned()));
        applet.send(Message::Search);
        let _ = applet.view_window(applet.popup.surface().unwrap().id);
        let _ = sender.send(Seen::Ended(applet.settings_view().search_message));
    });
    let seen = receiver.recv_timeout(Duration::from_secs(30));
    gate.open();
    match seen.expect("sending a search never ended") {
        Seen::Asked(url) => panic!("sending a search waited on a request for {url}"),
        Seen::Ended(message) => assert_eq!(message.as_deref(), Some(geocoder::SEARCHING)),
    }
}

// A new place text starts one round; the same place text with other
// decimals, or a new name alone, starts none, keeps the forecast already
// shown and changes only the place line.
#[test]
fn only_a_new_place_text_starts_a_round() {
    let mut applet = applet_with(denver_settings(), &[]);
    let shown = applet.refresh.model().map(|model| model.now);
    assert!(shown.is_some(), "the first rounds made a model");
    let same_text = Settings {
        latitude: Some(39.741),
        place_name: Some("Home".to_owned()),
        ..denver_settings()
    };
    let job = applet.apply_settings(same_text);
    assert!(job.is_none() && applet.refresh.idle());
    assert_eq!(applet.forecast_view().header.place, "Home");
    assert_eq!(applet.refresh.model().map(|model| model.now), shown);

    let elsewhere = Settings {
        latitude: Some(39.25),
        longitude: Some(-106.29),
        ..denver_settings()
    };
    let job = applet.apply_settings(elsewhere);
    assert!(job.is_some());
}

// Keys written one by one by another writer reach the applet as one
// reading of the watch each, within 300 ms. Nothing is applied until the
// watch has seen no change for that time: each reading's wait, run on a
// paused clock, ends 300 ms after it. Then the last reading is applied
// once, with one round, and the waits of the earlier readings apply
// nothing. A reading equal to the applet's state is no change. The read
// at start has answered, since nothing of the watch applies before it.
#[test]
fn keys_written_one_by_one_are_applied_once() {
    let mut applet = applet_with(denver_settings(), &[]);
    start_watch(&mut applet);
    let leadville = Settings {
        latitude: Some(39.25),
        longitude: Some(-106.29),
        place_name: Some("Leadville".to_owned()),
        ..denver_settings()
    };
    let readings = [
        Settings {
            latitude: leadville.latitude,
            ..denver_settings()
        },
        Settings {
            latitude: leadville.latitude,
            longitude: leadville.longitude,
            ..denver_settings()
        },
        leadville.clone(),
    ];
    // Each reading gives a task that waits out the quiet time and then
    // sends the message that applies it, which says which reading it ends.
    let mut settled = Vec::new();
    for reading in readings {
        let task = applet.update(Message::Watched(reading));
        assert_eq!(applet.refresh.settings(), Some(&denver_settings()));
        settled.push(quiet_time_of(task));
    }
    let last = settled.pop().unwrap();
    for message in settled {
        applet.send(message);
        assert_eq!(applet.refresh.settings(), Some(&denver_settings()));
        assert!(applet.refresh.idle());
    }
    applet.send(last);
    assert_eq!(applet.refresh.settings(), Some(&leadville));
    assert!(!applet.refresh.idle(), "the new place started no round");
    let job = applet.refresh.running_job();

    // The same values again, as the watch reads the applet's own write.
    let task = applet.update(Message::Watched(leadville.clone()));
    applet.send(quiet_time_of(task));
    assert_eq!(applet.refresh.running_job(), job);
}

/// Runs the task that a reading of the watch gave, and gives the one
/// message it sends, after checking that it came 300 ms after the
/// reading and not before.
fn quiet_time_of(task: Task<Message>) -> Message {
    let mut sent = run_task(task);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let (after, message) = sent.remove(0);
    assert_eq!(after, Duration::from_millis(300), "{message:?}");
    assert!(matches!(message, Message::Settled(_)), "{message:?}");
    message
}

/// The settings of Denver in Fahrenheit, and the applet that shows them
/// with its watch of the settings files started.
fn watched_in_fahrenheit() -> (Sundog, Settings) {
    let fahrenheit = Settings {
        unit: UnitSetting::Fahrenheit,
        ..denver_settings()
    };
    let mut applet = applet_with(fahrenheit.clone(), &[]);
    start_watch(&mut applet);
    (applet, fahrenheit)
}

// A place chosen while the settings folder cannot be written: the applet
// keeps the place it applied, the write gives one log line that names the
// transaction, and neither page shows a message. A plain file stands where
// the folder belongs, so the folder can be neither made nor written. A
// folder without write permission would not do: the offline build of the
// source archive runs as root of a user namespace, which may write there.
#[test]
fn a_write_that_fails_keeps_the_applied_place() {
    let mut applet = applet_answering_denver(denver_settings());
    let folder = settings_files(&applet);
    std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::fs::write(&folder, "").unwrap();

    applet.open_page(Page::Settings);
    let search = search_for(&mut applet, "Denver");
    applet.send(search.run());
    let _ = run_task(applet.update(Message::Choose(0)));
    // The log of a test is kept per thread, and the task wrote on a thread
    // of its own, so the same write runs once more here to count its lines.
    crate::take_logged();
    let chosen = entry("Denver, Colorado, United States", 39.73915, -104.9847);
    PlacesWrite {
        places: Some(vec![chosen.clone()]),
        current: CurrentWrite::Set(chosen),
    }
    .run(&applet.config_folder);
    let logged = crate::take_logged();

    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].contains("transaction"), "{logged:?}");
    assert_eq!(std::fs::read(&folder).unwrap(), b"");
    let settings = applet.settings_in_force();
    assert_eq!(
        settings.place_name(),
        Some("Denver, Colorado, United States")
    );
    assert_eq!(applet.settings_view().search_message, None);
    assert_eq!(
        applet.forecast_view().message.as_deref(),
        Some(view::WAITING)
    );
}

// Another writer's change of the interval is read by the watch, and before
// its quiet time ends the user picks a unit, then a place of the list,
// while the settings folder cannot be written. The failed writes bring no
// new reading, so the end of the quiet time applies the pending one: the
// interval becomes the other writer's 30 minutes, and the unit and the
// place stay as the user picked them, although the reading was taken
// before the picks. The read at start has answered before all this.
#[test]
fn a_reading_older_than_a_failed_write_keeps_the_choice_and_the_other_change() {
    let start = denver_and_leadville();
    let mut applet = applet_with(start.clone(), &[]);
    start_watch(&mut applet);
    let folder = settings_files(&applet);
    std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::fs::write(&folder, "").unwrap();
    applet.open_page(Page::Settings);
    let unit = page::UNIT_SETTINGS[1];
    assert_ne!(start.unit, unit);
    assert_ne!(start.refresh_minutes, 30);

    let reading = Settings {
        refresh_minutes: 30,
        ..start.clone()
    };
    let quiet = quiet_time_of(applet.update(Message::Watched(reading)));
    let _ = run_task(applet.update(Message::Unit(unit)));
    let press = choose_row(&applet, 1);
    let _ = run_task(applet.update(press));
    assert_eq!(std::fs::read(&folder).unwrap(), b"");
    applet.send(quiet);

    let settings = applet.settings_in_force();
    assert_eq!(settings.unit, unit);
    assert_eq!(settings.place_name(), Some("Leadville"));
    assert_eq!(settings.latitude, Some(39.2508));
    assert_eq!(settings.refresh_minutes, 30);
}

// Before the settings read at start answers, a reading of the watch and
// its quiet time apply nothing: no settings, no job, so no round and no
// read of a cache file. The answer then applies its settings and starts
// the read of the disk.
#[test]
fn a_reading_before_the_read_at_start_applies_nothing() {
    let provider = Counting::new(vec![Ok(())], crate::provider::sample_model());
    let mut applet = new_applet(Refresh::new(provider.clone(), None));

    let quiet = quiet_time_of(applet.update(Message::Watched(denver_settings())));
    applet.send(quiet);
    assert_eq!(applet.refresh.settings(), None);
    assert_eq!(applet.refresh.running_job(), None);
    assert_eq!(*provider.rounds.lock().unwrap(), 0);

    applet.send(Message::Started(denver_settings(), Viewed::default()));
    assert_eq!(applet.refresh.settings(), Some(&denver_settings()));
    assert!(applet.refresh.running_job().is_some());
}

// The user chooses Celsius while the settings folder cannot be written,
// so the write fails with one log line. A reading taken before the
// choice, which still holds Fahrenheit, then arrives; after its quiet
// time the applet still shows Celsius.
#[test]
fn a_reading_taken_before_a_failed_choice_keeps_the_choice() {
    let (mut applet, fahrenheit) = watched_in_fahrenheit();
    let folder = settings_files(&applet);
    std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::fs::write(&folder, "").unwrap();
    applet.open_page(Page::Settings);

    let _ = run_task(applet.update(Message::Unit(UnitSetting::Celsius)));
    let logged = crate::take_logged();
    assert_eq!(logged.len(), 1, "{logged:?}");
    let quiet = quiet_time_of(applet.update(Message::Watched(fahrenheit)));
    applet.send(quiet);
    assert_eq!(applet.settings_in_force().unit, UnitSetting::Celsius);
}

// The user chooses Celsius, and the watch reads that write back; while the
// reading waits for its quiet time, Restore Defaults is confirmed. The end
// of the quiet time then brings back no value of before the restore: the
// settings stay the defaults, with no place.
#[test]
fn a_reading_that_waits_through_a_restore_brings_nothing_back() {
    let (mut applet, fahrenheit) = watched_in_fahrenheit();
    applet.open_page(Page::Settings);
    let _ = run_task(applet.update(Message::Unit(UnitSetting::Celsius)));
    let celsius = Settings {
        unit: UnitSetting::Celsius,
        ..fahrenheit
    };
    let quiet = quiet_time_of(applet.update(Message::Watched(celsius)));

    applet.send(Message::RestoreAsked);
    applet.send(Message::Restore);
    assert_eq!(applet.refresh.settings(), Some(&Settings::default()));
    applet.send(quiet);
    assert_eq!(applet.refresh.settings(), Some(&Settings::default()));
}

// From settings in Fahrenheit, Restore Defaults is confirmed and the user
// then chooses Celsius. The watch then reads the defaults, whose unit
// follows the system: that is the restore's own write coming back, taken
// before the choice. After its quiet time the applet still shows Celsius,
// since the restore told the watch that it wrote every key.
#[test]
fn the_write_of_a_restore_coming_back_keeps_a_later_choice() {
    let (mut applet, _) = watched_in_fahrenheit();
    applet.open_page(Page::Settings);
    applet.send(Message::RestoreAsked);
    applet.send(Message::Restore);
    applet.send(Message::Unit(UnitSetting::Celsius));
    let defaults = Settings::default();
    assert_eq!(defaults.unit, UnitSetting::System);

    let quiet = quiet_time_of(applet.update(Message::Watched(defaults)));
    applet.send(quiet);
    assert_eq!(applet.settings_in_force().unit, UnitSetting::Celsius);
}

// With Denver as the current place of a list of two, the user chooses
// Leadville and then Denver again. The watch then reads the config as the
// first choice wrote it, with Leadville. After its quiet time the applet
// still has Denver, since each choice told the watch the keys of the place
// that it wrote.
#[test]
fn the_write_of_an_earlier_place_coming_back_keeps_the_later_place() {
    let mut applet = applet_with(denver_and_leadville(), &[]);
    start_watch(&mut applet);
    applet.open_page(Page::Settings);
    applet.send(choose_row(&applet, 1));
    let leadville = applet.settings_in_force().clone();
    assert_eq!(leadville.place_name(), Some("Leadville"));
    applet.send(choose_row(&applet, 0));
    assert_eq!(applet.settings_in_force().place_name(), Some("Denver"));

    let quiet = quiet_time_of(applet.update(Message::Watched(leadville)));
    applet.send(quiet);
    let settings = applet.settings_in_force();
    assert_eq!(settings.place_name(), Some("Denver"));
    assert_eq!(settings.latitude, Some(39.7392));
}

/// Writes a named Denver to the applet's config folder as its earlier
/// place and list, and gives the folder of the key files.
fn write_denver(applet: &Sundog) -> std::path::PathBuf {
    let denver = entry("Denver, Colorado, United States", 39.7392, -104.9903);
    PlacesWrite {
        places: Some(vec![denver.clone()]),
        current: CurrentWrite::Set(denver),
    }
    .run(&applet.config_folder);
    settings_files(applet)
}

/// Denver with the name that the search gives it.
fn named_denver() -> Settings {
    Settings {
        place_name: Some("Denver, Colorado, United States".to_owned()),
        ..denver_settings()
    }
}

/// Settings that list Denver, the current place, and Leadville after it.
fn denver_and_leadville() -> Settings {
    settings_listing(vec![
        entry("Denver", 39.7392, -104.9903),
        entry("Leadville", 39.2508, -106.2925),
    ])
}

/// What an action on My places did: the keys it writes in its one
/// transaction and whether it started a round, with the task that writes
/// the keys and runs the round, as the update returns it.
struct Acted {
    keys: Vec<&'static str>,
    round: bool,
    task: Task<Message>,
}

/// The place text of the applet's place, when one is set. A change of it,
/// or no place where there was one, is a change of place.
fn place_text(applet: &Sundog) -> Option<String> {
    applet.refresh.place().map(|p| p.text.clone())
}

/// Does an action on the applet and hands what it applied to the task
/// that the update would return for it, after noting its keys and its
/// round.
fn acted(
    applet: &mut Sundog,
    action: impl FnOnce(&mut Sundog) -> Option<Applied>,
) -> Option<Acted> {
    let (write, job) = action(applet)?;
    let keys = write
        .keys()
        .into_iter()
        .map(crate::config::Key::name)
        .collect();
    let round = job.is_some();
    let task = applet.write_places(Some((write, job)));
    Some(Acted { keys, round, task })
}

/// Types `typed` in the coordinates field and adds it, as `Add` does.
fn add_typed(applet: &mut Sundog, typed: &str) -> Option<Acted> {
    applet.send(Message::CoordinatesInput(typed.to_owned()));
    acted(applet, Sundog::add_coordinates)
}

// Coordinates of another place, typed as a plain pair of decimals with a
// Unicode minus sign, are added to My places with no name and made
// current at once, with one round: one transaction writes the list, the
// two coordinates as typed and a name of `None`, which replaces the old
// name in the files. The field is then empty. A refused text, among them
// an exponent and a longitude off the globe, shows its message under the
// field and changes nothing; the next action clears the message. The
// button is `Add`.
#[test]
fn typed_coordinates_are_added_as_a_place_and_empty_the_field() {
    assert_eq!(page::ADD, "Add");
    let mut applet = applet_with(named_denver(), &[]);
    let files = write_denver(&applet);
    applet.open_page(Page::Settings);
    let added =
        add_typed(&mut applet, "39.2508, \u{2212}106.2925").expect("a passing text adds its place");
    assert!(added.round, "the new place started no round");
    assert_eq!(
        added.keys,
        ["places", "latitude", "longitude", "place_name"]
    );
    let task = added.task;
    let settings = applet.settings_in_force();
    assert_eq!(settings.latitude, Some(39.2508));
    assert_eq!(settings.longitude, Some(-106.2925));
    assert_eq!(settings.place_name, None);
    let shown = applet.settings_view();
    assert_eq!(shown.places.len(), 2);
    assert_eq!(shown.places[1].title, "39.25, -106.29");
    assert!(shown.places[1].current);
    assert_eq!(shown.coordinates_field, "");
    assert_eq!(shown.coordinates_message, None);

    let sent = run_task(task);
    assert_eq!(rounds_in(&sent), 1);
    let read = written(&applet);
    assert_eq!(read.latitude, Some(39.2508));
    assert_eq!(read.longitude, Some(-106.2925));
    assert_eq!(read.place_name, None);
    assert_eq!(read.places.len(), 2);
    assert_eq!(
        std::fs::read_to_string(files.join("place_name")).unwrap(),
        "None"
    );

    let before = applet.refresh.settings().cloned();
    for (typed, message) in [
        ("1e1, 2", page::COORDINATES_FORM),
        ("39.74, 181", page::LONGITUDE_RANGE),
    ] {
        applet.send(Message::CoordinatesInput(typed.to_owned()));
        assert!(applet.add_coordinates().is_none(), "{typed}");
        let shown = applet.settings_view();
        assert_eq!(shown.coordinates_message, Some(message), "{typed}");
        assert_eq!(shown.coordinates_field, typed, "{typed}");
        assert_eq!(applet.refresh.settings().cloned(), before, "{typed}");
    }
    applet.send(choose_row(&applet, 1));
    assert_eq!(applet.settings_view().coordinates_message, None);
}

// The forms with N, S, E and W are added the same way: `48.26°N 113.91°W`
// adds the place at latitude 48.26 and longitude -113.91 and empties the
// field. `113.91W 48.26N`, whose letters are in the wrong order, is
// refused with its message and changes nothing, so the longitude is never
// taken for the latitude.
#[test]
fn coordinates_with_their_hemispheres_are_added_in_their_order() {
    let mut applet = applet_with(Settings::default(), &[]);
    applet.open_page(Page::Settings);
    assert!(add_typed(&mut applet, "113.91W 48.26N").is_none());
    assert_eq!(
        applet.settings_view().coordinates_message,
        Some(page::HEMISPHERE_ORDER)
    );
    assert_eq!(applet.refresh.place(), None);

    assert!(add_typed(&mut applet, "48.26\u{b0}N 113.91\u{b0}W").is_some());
    let settings = applet.settings_in_force();
    assert_eq!(settings.latitude, Some(48.26));
    assert_eq!(settings.longitude, Some(-113.91));
    let shown = applet.settings_view();
    assert_eq!(shown.coordinates_field, "");
    assert_eq!(shown.coordinates_message, None);
    assert_eq!(shown.places[0].title, "48.26, -113.91");
    assert_eq!(
        shown.places[0].subtitle,
        "Typed coordinates \u{b7} current place"
    );
}

// Each entry of the unit's list, the system's among them, is applied at
// once and its task writes the key `unit` with the entry's value: the
// panel text and the forecast page change to the unit that applies, the
// list shows the entry, and no round starts. The system gives Celsius
// here, so that its entry changes the texts after the Fahrenheit one.
#[test]
fn each_unit_choice_is_written_and_changes_the_texts_at_once() {
    let mut applet = applet_with(denver_settings(), &[]);
    applet.refresh.set_system(System {
        unit: Unit::Celsius,
        ..System::default()
    });
    applet.wall = || crate::provider::sample_model().now;
    applet.open_page(Page::Settings);
    let now = crate::provider::sample_model().now;
    let files = write_denver(&applet);

    for (index, suffix, file) in [
        (2, "°C", "Celsius"),
        (1, "°F", "Fahrenheit"),
        (0, "°C", "System"),
    ] {
        let unit = page::UNIT_SETTINGS[index];
        let task = applet.update(Message::Unit(unit));
        assert!(applet.refresh.idle(), "{unit:?} started a round");
        assert_eq!(applet.settings_in_force().unit, unit);
        assert_eq!(applet.settings_view().unit.shown, index);
        let panel = view::panel(&applet.refresh.view_state(), now);
        assert!(panel.text.ends_with(suffix), "{}", panel.text);
        // The large temperature is the one text of the page with the
        // unit's letter; the strip and the days leave it out.
        let forecast = applet.forecast_view();
        let current = forecast.current.expect("the page has a forecast");
        assert!(current.temperature.ends_with(suffix));
        let sent = run_task(task);
        assert_eq!(rounds_in(&sent), 0, "{unit:?} started a round");
        assert_eq!(std::fs::read_to_string(files.join("unit")).unwrap(), file);
    }
}

// A choice of interval is applied at once and its task writes the key
// `refresh_minutes`; the list then shows it as chosen. A value
// written by hand between the usual choices is listed among them.
#[test]
fn a_refresh_choice_is_written_and_shown() {
    let mut applet = applet_with(denver_settings(), &[]);
    applet.open_page(Page::Settings);
    let shown = applet.settings_view();
    assert_eq!(shown.refresh_choices, page::REFRESH_CHOICES);
    assert_eq!(shown.refresh_shown, 15);

    let files = write_denver(&applet);
    let task = applet.update(Message::RefreshMinutes(60));
    assert_eq!(applet.settings_in_force().refresh_minutes, 60);
    assert_eq!(applet.settings_view().refresh_shown, 60);
    let _ = run_task(task);
    assert_eq!(
        std::fs::read_to_string(files.join("refresh_minutes")).unwrap(),
        "60"
    );

    let _ = applet.apply_settings(Settings {
        refresh_minutes: 90,
        ..denver_settings()
    });
    let shown = applet.settings_view();
    assert_eq!(shown.refresh_choices, [5, 10, 15, 30, 60, 90, 120]);
    assert_eq!(shown.refresh_shown, 90);
    applet.send(Message::RefreshMinutes(5));
    assert_eq!(applet.settings_view().refresh_shown, 5);
}

// While the settings page is shown with a typed search and its results,
// another writer changes the unit alone. After the watch's quiet time the
// page shows the new unit, the search field and its results stay, and a
// text typed in the coordinates field stays as typed.
#[test]
fn a_change_of_the_unit_elsewhere_keeps_the_typed_coordinates() {
    let mut applet = applet_answering_denver(named_denver());
    applet.open_page(Page::Settings);
    let search = search_for(&mut applet, "Denver");
    applet.send(search.run());
    applet.send(Message::CoordinatesInput("39.5, -106".to_owned()));

    let celsius = Settings {
        unit: UnitSetting::Celsius,
        ..named_denver()
    };
    watched(&mut applet, celsius);
    let shown = applet.settings_view();
    assert_eq!(shown.unit.shown, 2);
    assert_eq!(shown.coordinates_field, "39.5, -106");
    assert_eq!(shown.search_field, "Denver");
    assert_eq!(shown.results.len(), 10);
    assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Settings));
}

// While the settings page is shown with a typed search, its results, a
// text in the coordinates field and the message of a full list, another
// writer changes the place, its name, the list of places and every
// drop-down. After the watch's quiet time the rows of My places are the
// new list with the new place marked, and each drop-down shows its new
// value; both fields, the results and the message stay as they were.
#[test]
fn a_change_by_another_writer_updates_every_item_and_keeps_the_fields() {
    let full = ten_places(|name, n| entry(name, 30.0 + n, -100.0));
    let mut applet = applet_answering_denver(settings_listing(full));
    applet.open_page(Page::Settings);
    let search = search_for(&mut applet, "Denver");
    applet.send(search.run());
    applet.send(Message::Choose(0));
    assert_eq!(
        applet.settings_view().coordinates_message,
        Some(crate::places::FULL)
    );
    applet.send(Message::CoordinatesInput("48.26N 113.91W".to_owned()));
    let before = applet.settings_view();

    let leadville = entry("Leadville, Colorado, United States", 39.25, -106.29);
    let elsewhere = Settings {
        latitude: Some(leadville.latitude),
        longitude: Some(leadville.longitude),
        place_name: leadville.name.clone(),
        places: vec![named_denver_entry(), leadville],
        unit: UnitSetting::Celsius,
        clock: ClockSetting::TwentyFourHour,
        decimal_mark: DecimalMarkSetting::Comma,
        refresh_minutes: 60,
        alert_mark: AlertMark::Off,
        alert_icon: crate::config::AlertIcon::Badge,
        new_place_source: Some(crate::provider::SOURCES[1].to_owned()),
        alerts_with_other_sources: false,
    };
    watched(&mut applet, elsewhere);
    let shown = applet.settings_view();
    let titles: Vec<_> = shown.places.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Denver, Colorado, United States",
            "Leadville, Colorado, United States"
        ]
    );
    assert!(!shown.places[0].current && shown.places[1].current);
    assert_eq!(shown.unit.shown, 2);
    assert_eq!(shown.clock.shown, 2);
    assert_eq!(shown.decimal_mark.shown, 2);
    assert_eq!(shown.refresh_shown, 60);
    assert_eq!(shown.alert_mark.shown, 6);
    assert_eq!(shown.new_place_source.shown, 2);
    assert!(!shown.alerts_switch.on);
    assert_eq!(shown.search_field, before.search_field);
    assert_eq!(shown.search_field, "Denver");
    assert_eq!(shown.results, before.results);
    assert_eq!(shown.coordinates_field, "48.26N 113.91W");
    assert_eq!(shown.coordinates_message, Some(crate::places::FULL));
    assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Settings));
}

/// The settings page shown with My places `places`, the first one
/// current, and the message of a refused text under the coordinates field.
fn applet_refusing_with(places: Vec<PlaceEntry>) -> Sundog {
    let mut applet = applet_with(settings_listing(places), &[]);
    applet.open_page(Page::Settings);
    applet.send(Message::CoordinatesInput("north".to_owned()));
    applet.send(Message::AddCoordinates);
    assert_eq!(
        applet.settings_view().coordinates_message,
        Some(page::COORDINATES_FORM)
    );
    applet
}

/// The names of the rows of My places as the page draws them.
fn titles(applet: &Sundog) -> Vec<String> {
    let shown = applet.settings_view();
    shown.places.into_iter().map(|row| row.title).collect()
}

// My places is drawn as A, B and C, with A current, and the press on row 0
// and the one on the delete button of row 1 are taken from that drawing.
// Before they are handled another program changes the list to B and C,
// with C current. Both presses are dropped: nothing is written, C stays
// current, B and C stay listed, and the message under the coordinates
// field stays. Once the list is drawn again, the press on row 0, which
// now holds B, makes B current.
#[test]
fn a_press_on_a_row_drawn_before_another_program_changed_the_list_is_dropped() {
    let [a, b, c] = [
        entry("A", 39.0, -105.0),
        entry("B", 40.0, -105.0),
        entry("C", 41.0, -105.0),
    ];
    let mut applet = applet_refusing_with(vec![a, b.clone(), c.clone()]);
    let choose_a = choose_row(&applet, 0);
    let remove_b = remove_row(&applet, 1);

    let mut elsewhere = settings_listing(vec![c.clone(), b.clone()]);
    elsewhere.places = vec![b, c];
    watched(&mut applet, elsewhere);
    assert_eq!(titles(&applet), ["B", "C"]);
    let held = applet.settings_in_force().clone();
    assert_eq!(held.place_name(), Some("C"));
    let folder = settings_files(&applet);
    delete_key_files(&folder);

    for press in [choose_a, remove_b] {
        let label = format!("{press:?}");
        let sent = run_task(applet.update(press));
        assert!(sent.is_empty(), "{label}");
        assert_eq!(files_in(&folder).len(), 0, "{label}");
        assert_eq!(applet.settings_in_force(), &held, "{label}");
        assert_eq!(
            applet.settings_view().coordinates_message,
            Some(page::COORDINATES_FORM),
            "{label}"
        );
    }

    applet.send(choose_row(&applet, 0));
    assert_eq!(applet.settings_in_force().place_name(), Some("B"));
    assert_eq!(titles(&applet), ["B", "C"]);
    assert_eq!(applet.settings_view().coordinates_message, None);
}

// Two presses on the delete button of row 1, drawn as B in the list A, B
// and C, are handled one after the other, as the toolkit hands over every
// press made before the next drawing at once. The first removes B; the
// second finds C at row 1 and is dropped, so that A and C stay.
#[test]
fn two_presses_on_one_delete_button_before_the_next_drawing_remove_one_place() {
    let [a, b, c] = [
        entry("A", 39.0, -105.0),
        entry("B", 40.0, -105.0),
        entry("C", 41.0, -105.0),
    ];
    let mut applet = applet_refusing_with(vec![a, b, c]);
    let remove_b = remove_row(&applet, 1);
    applet.send(remove_b.clone());
    assert_eq!(titles(&applet), ["A", "C"]);
    applet.send(remove_b);
    assert_eq!(titles(&applet), ["A", "C"]);
    assert_eq!(applet.settings_in_force().place_name(), Some("A"));
}

/// The bytes and the time of change of each file in `folder`, by name;
/// none before the first write makes the folder.
fn files_in(folder: &std::path::Path) -> BTreeMap<String, (Vec<u8>, std::time::SystemTime)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return BTreeMap::new();
    };
    entries
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            (name, (std::fs::read(&path).unwrap(), modified))
        })
        .collect()
}

/// Sets the time of change of each file in `folder` far back, so that a
/// write of the same bytes, even at once, shows as a new time.
fn age_files(folder: &std::path::Path) {
    let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    for entry in std::fs::read_dir(folder).unwrap() {
        let file = std::fs::File::options()
            .write(true)
            .open(entry.unwrap().path())
            .unwrap();
        file.set_modified(long_ago).unwrap();
    }
}

// Each item of the page, with the message of a refused text under the
// coordinates field: a press on the value that the item shows as chosen
// writes no file and changes no time of change in the config folder, and
// the message stays. A press on another value writes the item's key and
// clears the message. Denver is inside the area of the US service, so
// that the alert mark and the alert icon take a choice.
#[test]
fn a_press_on_the_value_already_chosen_writes_nothing_and_keeps_the_message() {
    let us_place = PlaceEntry {
        area: crate::provider::Area::Inside,
        ..denver()
    };
    let mut applet = applet_refusing_with(vec![us_place]);
    let folder = write_denver(&applet);
    let held = applet.settings_in_force().clone();
    let cases = [
        (
            "unit",
            Message::Unit(held.unit),
            Message::Unit(UnitSetting::Celsius),
        ),
        (
            "clock",
            Message::Clock(held.clock),
            Message::Clock(ClockSetting::TwentyFourHour),
        ),
        (
            "decimal_mark",
            Message::DecimalMark(held.decimal_mark),
            Message::DecimalMark(DecimalMarkSetting::Comma),
        ),
        (
            "refresh_minutes",
            Message::RefreshMinutes(held.refresh_minutes),
            Message::RefreshMinutes(60),
        ),
        (
            "alert_icon",
            Message::AlertIcon(held.alert_icon),
            Message::AlertIcon(crate::config::AlertIcon::Badge),
        ),
        (
            "alert_mark",
            Message::AlertMark(held.alert_mark),
            Message::AlertMark(page::ALERT_MARKS[0]),
        ),
        (
            "new_place_source",
            Message::NewPlaceSource(held.new_place_source.as_deref().map(leaked)),
            Message::NewPlaceSource(Some(crate::provider::SOURCES[1])),
        ),
    ];
    assert!(applet.settings_view().alert_mark_item.enabled);
    assert!(applet.settings_view().alert_icon.available);
    for (key, same, other) in cases {
        if applet.settings_view().coordinates_message.is_none() {
            applet.send(Message::AddCoordinates);
        }
        age_files(&folder);
        let before = files_in(&folder);
        let sent = run_task(applet.update(same.clone()));
        assert!(sent.is_empty(), "{key}");
        assert_eq!(files_in(&folder), before, "{key}");
        assert_eq!(
            applet.settings_view().coordinates_message,
            Some(page::COORDINATES_FORM),
            "{key}"
        );
        let _ = run_task(applet.update(other.clone()));
        assert!(folder.join(key).exists(), "{key}");
        assert_eq!(applet.settings_view().coordinates_message, None, "{key}");
        // The value just written is now the one already chosen.
        applet.send(Message::AddCoordinates);
        age_files(&folder);
        let before = files_in(&folder);
        let _ = run_task(applet.update(other));
        assert_eq!(files_in(&folder), before, "{key}");
    }
}

// The alert mark is greyed, since Denver's area is not known and so no
// place of My places has alerts. A choice of the list that arrives then,
// made just before the item was greyed, writes nothing and keeps the
// value and the message under the coordinates field.
#[test]
fn a_choice_of_the_alert_mark_while_it_is_greyed_writes_nothing() {
    let mut applet = applet_refusing_with(vec![denver()]);
    assert!(!applet.settings_view().alert_mark_item.enabled);
    let folder = settings_files(&applet);
    delete_key_files(&folder);
    let held = applet.settings_in_force().clone();
    let sent = run_task(applet.update(Message::AlertMark(page::ALERT_MARKS[5])));
    assert!(sent.is_empty());
    assert!(!folder.join("alert_mark").exists());
    assert_eq!(applet.settings_in_force(), &held);
    assert_eq!(
        applet.settings_view().coordinates_message,
        Some(page::COORDINATES_FORM)
    );
}

// The page's own step, with the message of a refused text and an open
// source list, takes a `Restore` that comes with no question shown, at
// rest and after a restore: it asks for nothing and leaves every part of
// the page, the message and the open list among them.
#[test]
fn the_page_drops_a_restore_with_no_question_shown() {
    let set_up = |shown: &mut SettingsPage| {
        shown.step(page::PageEvent::CoordinatesAdded(Err(
            page::COORDINATES_FORM,
        )));
        shown.step(page::PageEvent::ListPressed(0, Some(denver())));
        assert_eq!(shown.open_row(), Some(0));
    };
    let dropped = |shown: &mut SettingsPage, label: &str| {
        let before = shown.clone();
        assert!(
            shown.step(page::PageEvent::RestoreConfirmed).is_empty(),
            "{label}"
        );
        assert_eq!(*shown, before, "{label}");
    };
    let mut shown = SettingsPage::default();
    set_up(&mut shown);
    assert_eq!(shown.restore(), page::Restore::Row);
    dropped(&mut shown, "at rest");

    shown.step(page::PageEvent::RestoreAsked);
    assert_eq!(
        shown.step(page::PageEvent::RestoreConfirmed),
        [page::PageEffect::Restore]
    );
    assert_eq!(shown.restore(), page::Restore::Done);
    set_up(&mut shown);
    dropped(&mut shown, "after a restore");
}

/// Denver as an entry of My places, with the name the search gives it.
fn named_denver_entry() -> PlaceEntry {
    entry("Denver, Colorado, United States", 39.74, -104.99)
}

// After a search for Denver the settings page is drawn with its 10
// results. Each result is one button as wide as the page, holding its
// glyph, its label and its coordinates on one line inside it. In the group
// `Add a place` the results come after the search row, then the credit
// line of the search, then the coordinates row, from top to bottom. In
// the popup the page takes the popup's largest height: the top row with
// `Back` and its divider stay whole at the top, and the list scrolls in
// the room below them, inside the padding.
#[test]
fn the_result_list_is_drawn_as_one_wide_button_for_each_place() {
    let mut applet = applet_answering_denver(denver_settings());
    applet.open_page(Page::Settings);
    let answer = search_for(&mut applet, "Denver").run();
    applet.send(answer);
    let _ = applet.view_window(applet.popup.surface().unwrap().id);
    let shown = applet.settings_view();
    assert_eq!(shown.results.len(), 10);

    for (index, (label, place)) in shown.results.iter().enumerate() {
        let result = layout_in(
            settings_ui::result_button(index, label, place),
            CONTENT_WIDTH,
        );
        assert_eq!(result.bounds().width, CONTENT_WIDTH);
        let parts = leaves(&result);
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert!(parts.iter().all(|p| p.x + p.width <= CONTENT_WIDTH));
        assert!(parts.windows(2).all(|p| p[1].x >= p[0].x + p[0].width));
    }

    let group = layout_in(settings_ui::add_place(&shown), CONTENT_WIDTH);
    let rows = group.children();
    // The search, the results, the attribution, the coordinates, then a
    // divider and the item of the source of new places.
    assert_eq!(rows.len(), 6);
    let results = &rows[1].children()[0];
    assert_eq!(results.children().len(), shown.results.len());
    let attribution = &rows[2];
    let coordinates = &rows[3];
    assert_eq!(rows[4].bounds().height, 1.0);
    assert!(rows[5].bounds().y > coordinates.bounds().y);
    let list = rows[1].bounds();
    assert!(attribution.bounds().y >= list.y + list.height);
    assert!(coordinates.bounds().y > attribution.bounds().y);
    assert_eq!(leaves(attribution).len(), 1);

    let (size, list) = popup_layout(settings_page(shown));
    assert_eq!(size.height, POPUP_MAX_HEIGHT);
    assert_eq!(
        list.y,
        POPUP_PADDING + settings_ui::TOP_ROW + 1.0 + 2.0 * settings_ui::TOP_GAP
    );
    assert!(list.y + list.height <= POPUP_MAX_HEIGHT - POPUP_PADDING);
}

/// The Denver forecast at the place of the tooltip's cases, with clear
/// skies and 0.6 in of snow, so that its tooltip holds a sunrise time and
/// its snow amount a decimal mark.
fn clear_denver() -> (crate::provider::Forecast, Settings) {
    let mut model = crate::provider::sample_model();
    let current = model.current.as_mut().unwrap();
    current.condition = crate::provider::Condition::from_name("clear").unwrap();
    current.snow_mm = Some(15.24);
    let settings = Settings {
        latitude: Some(39.74),
        longitude: Some(-104.99),
        ..Settings::default()
    };
    (model, settings)
}

/// The tooltip case of the expected table that is named `name`.
fn tooltip_case(name: &str) -> serde_json::Value {
    let cases = crate::testing::v02::expected("expected/panel/tooltip.json");
    let case = cases.as_array().unwrap().iter().find(|c| c["case"] == name);
    case.expect("the case is in the table").clone()
}

/// The times of the hours of the forecast page on the clock, `Now` and the
/// hour at midnight left out: the hour at midnight shows the weekday on
/// either clock.
fn hour_times(applet: &Sundog) -> Vec<String> {
    let page = applet.forecast_view();
    let hours = page.hourly.iter().filter(|hour| !hour.day_start);
    let times = hours.map(|hour| hour.time.clone());
    times.filter(|time| time != popup::NOW).collect()
}

/// The value of the snow tile of the forecast page.
fn snow_tile(applet: &Sundog) -> String {
    let page = applet.forecast_view();
    let current = page.current.expect("the page has a forecast");
    let tile = current.tiles.iter().find(|tile| tile.label == "Snow");
    tile.expect("the page has a snow tile").value.clone()
}

// Each row of the table of choices for the unit, the clock and the
// decimal mark, with the system value of the row and the key's value set
// as another writer would: the settings page shows the row's entries in
// order, the first saying what the system gives, and the row's entry as
// chosen, and the value that applies is the row's. Each of the twelve rows
// of the alert mark puts its text in the key file, or removes the file,
// as a hand edit would; the settings read from the file show the seven
// entries with the row's entry chosen and apply the row's value. Among
// them an older `SlowBlink`, a `Blink( 3 )` with spaces, which RON reads
// as `Blink(3)`, and a broken `Blink(6)`, which falls back to the
// default rather than to the nearest period. Each configured value
// of the table of intervals gives its list in `Refresh every`. A choice
// of the unit, of the clock and of the decimal mark then writes its key
// with its value and changes the times and the snow amount of the
// forecast page and the tooltip's sunrise at once, with no round; so does
// a choice of interval on the page.
#[test]
fn each_choice_shows_its_entries_and_applies_at_once() {
    let (model, settings) = clear_denver();
    let mut applet = applet_showing(model, settings.clone());
    applet.wall = super::tests::test_wall;
    let now = tooltip_case("denver-clear-sunrise")["input"].time("now");
    super::tests::set_wall(now);
    applet.open_page(Page::Settings);

    let mut alert_marks = 0;
    for row in crate::testing::v02::read_tsv("expected/settings/choices.tsv") {
        let (key, config, system) = (&row["setting"], &row["config"], &row["system"]);
        let mut values = System::default();
        let mut changed = settings.clone();
        let (shown, applied) = match key.as_str() {
            "unit" => {
                values.unit = if system == "celsius" {
                    Unit::Celsius
                } else {
                    Unit::Fahrenheit
                };
                changed.unit = ron::from_str(config).unwrap();
                applet.refresh.set_system(values);
                let _ = applet.apply_settings(changed);
                let applied = match applet.refresh.unit() {
                    Unit::Fahrenheit => "fahrenheit",
                    Unit::Celsius => "celsius",
                };
                (applet.settings_view().unit, applied.to_owned())
            }
            "clock" => {
                values.clock = if system == "24" {
                    texts::Clock::TwentyFour
                } else {
                    texts::Clock::Twelve
                };
                changed.clock = ron::from_str(config).unwrap();
                applet.refresh.set_system(values);
                let _ = applet.apply_settings(changed);
                let applied = match applet.refresh.clock() {
                    texts::Clock::Twelve => "12",
                    texts::Clock::TwentyFour => "24",
                };
                (applet.settings_view().clock, applied.to_owned())
            }
            "decimal_mark" => {
                values.decimal_mark = if system == "comma" {
                    texts::DecimalMark::Comma
                } else {
                    texts::DecimalMark::Point
                };
                changed.decimal_mark = ron::from_str(config).unwrap();
                applet.refresh.set_system(values);
                let _ = applet.apply_settings(changed);
                let applied = match applet.refresh.decimal_mark() {
                    texts::DecimalMark::Point => "point",
                    texts::DecimalMark::Comma => "comma",
                };
                (applet.settings_view().decimal_mark, applied.to_owned())
            }
            "alert_mark" => {
                alert_marks += 1;
                let file = settings_files(&applet).join("alert_mark");
                if config == "-" {
                    let _ = std::fs::remove_file(&file);
                } else {
                    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                    std::fs::write(&file, config).unwrap();
                }
                changed.alert_mark = written(&applet).alert_mark;
                let _ = applet.apply_settings(changed);
                let read = applet.settings_in_force().alert_mark;
                let applied = ron::to_string(&read).unwrap();
                (applet.settings_view().alert_mark, applied)
            }
            other => panic!("unknown setting {other}"),
        };
        let name = format!("{key} {config} {system}");
        assert_eq!(shown.entries.join(" | "), row["entries"], "{name}");
        assert_eq!(shown.shown.to_string(), row["shown"], "{name}");
        assert_eq!(applied, row["applied"], "{name}");
    }
    assert_eq!(alert_marks, 12);

    for row in crate::testing::v02::read_tsv("expected/settings/intervals.tsv") {
        let minutes: u32 = row["config"].parse().unwrap();
        let _ = applet.apply_settings(Settings {
            refresh_minutes: minutes,
            ..settings.clone()
        });
        let shown = applet.settings_view();
        let texts: Vec<String> = shown
            .refresh_choices
            .iter()
            .map(|m| page::minutes_text(*m))
            .collect();
        assert_eq!(texts.join(", "), row["options"], "{minutes}");
        assert_eq!(
            page::minutes_text(shown.refresh_shown),
            row["selected"],
            "{minutes}"
        );
    }

    let _ = applet.apply_settings(settings.clone());
    applet.refresh.set_system(System::default());
    let files = write_denver(&applet);
    let twelve = (hour_times(&applet), applet.panel_view(now).tooltip);
    assert!(
        twelve.0.iter().all(|time| time.ends_with('M')),
        "{twelve:?}"
    );
    assert_eq!(snow_tile(&applet), "0.6 in");

    let steps = [
        (Message::Unit(page::UNIT_SETTINGS[2]), "unit", "Celsius"),
        (
            Message::Clock(ClockSetting::TwentyFourHour),
            "clock",
            "TwentyFourHour",
        ),
        (
            Message::DecimalMark(DecimalMarkSetting::Comma),
            "decimal_mark",
            "Comma",
        ),
        (Message::RefreshMinutes(30), "refresh_minutes", "30"),
    ];
    for (message, key, file) in steps {
        let task = applet.update(message);
        assert!(applet.refresh.idle(), "{key} started a round");
        let sent = run_task(task);
        assert_eq!(rounds_in(&sent), 0, "{key} started a round");
        assert_eq!(std::fs::read_to_string(files.join(key)).unwrap(), file);
    }
    let shown = applet.settings_view();
    assert_eq!(
        (
            shown.unit.shown,
            shown.clock.shown,
            shown.decimal_mark.shown,
            shown.refresh_shown
        ),
        (2, 2, 2, 30)
    );
    let times = hour_times(&applet);
    assert_eq!(times.len(), twelve.0.len());
    assert!(
        times
            .iter()
            .all(|time| time.len() == 5 && time.as_bytes()[2] == b':'),
        "{times:?}"
    );
    assert_eq!(snow_tile(&applet), "1,5 cm");
    let tooltip = applet.panel_view(now).tooltip;
    assert_ne!(tooltip, twelve.1);
}

// The tooltip of the clear Denver forecast at its sunrise, with the clock
// set to 12 hours and then to 24, is the case `denver-clear-sunrise` and
// then `denver-clear-sunrise-24-hour` of the table of tooltips, line by
// line: the sunrise time follows the setting at once. No other line of the
// tooltip changes with the clock, and none changes with the decimal mark,
// since the tooltip shows no snow amount. With the clock on the system's
// and the system on 24 hours, the tooltip is the 24-hour one.
#[test]
fn the_sunrise_time_of_the_tooltip_follows_the_clock_setting() {
    let (model, settings) = clear_denver();
    let mut applet = applet_showing(model, settings);
    applet.wall = super::tests::test_wall;
    // The choices are made where the user makes them.
    applet.open_page(Page::Settings);
    let lines = |name: &str| -> Vec<String> {
        let case = tooltip_case(name);
        case.texts("lines").into_iter().map(str::to_owned).collect()
    };
    // The two cases differ in their clock alone.
    let mut input = tooltip_case("denver-clear-sunrise")["input"].clone();
    assert_eq!(input["clock"], "12");
    input["clock"] = "24".into();
    assert_eq!(input, tooltip_case("denver-clear-sunrise-24-hour")["input"]);
    let now = input.time("now");
    super::tests::set_wall(now);

    let tooltip = |applet: &mut Sundog, clock, mark| {
        applet.send(Message::Clock(clock));
        applet.send(Message::DecimalMark(mark));
        applet.panel_view(now).tooltip
    };
    let twelve = tooltip(
        &mut applet,
        ClockSetting::TwelveHour,
        DecimalMarkSetting::Point,
    );
    assert_eq!(twelve, lines("denver-clear-sunrise"));
    let twenty_four = tooltip(
        &mut applet,
        ClockSetting::TwentyFourHour,
        DecimalMarkSetting::Point,
    );
    assert_eq!(twenty_four, lines("denver-clear-sunrise-24-hour"));
    let differing: Vec<usize> = (0..twelve.len())
        .filter(|i| twelve[*i] != twenty_four[*i])
        .collect();
    assert_eq!(differing, [1]);
    for mark in [DecimalMarkSetting::Comma, DecimalMarkSetting::System] {
        assert_eq!(
            tooltip(&mut applet, ClockSetting::TwelveHour, mark),
            twelve,
            "{mark:?}"
        );
        assert_eq!(
            tooltip(&mut applet, ClockSetting::TwentyFourHour, mark),
            twenty_four,
            "{mark:?}"
        );
    }

    applet.refresh.set_system(System {
        clock: texts::Clock::TwentyFour,
        ..System::default()
    });
    assert_eq!(
        tooltip(
            &mut applet,
            ClockSetting::System,
            DecimalMarkSetting::System
        ),
        twenty_four
    );
}

// Four of the seven entries of the list `Alert mark on the panel`, steady,
// off, a blink of 1 s and the default blink of 2 s, each chosen with a
// severe alert that is active: the choice writes the key `alert_mark` as
// the name of its value, never the words of the entry, reads back as that
// value, shows as chosen, and starts no round. The open popup has read
// the alerts, so the test then closes it and holds the same alerts under
// new IDs, which are not read: the panel's frames are then those that
// `expected/panel/mark.tsv` gives for that setting.
#[test]
fn each_alert_mark_choice_is_written_as_its_value_and_the_frames_follow() {
    // The list takes a choice only while a place of My places has alerts,
    // so Denver is known to be inside the area of the US service.
    let mut settings = denver_settings();
    settings.places = crate::places::my_places(&settings);
    settings.places[0].area = crate::provider::Area::Inside;
    let mut applet = applet_with(settings, &[]);
    let fetched = super::tests::at("2026-11-24T20:36:49Z");
    applet.wall = super::tests::test_wall;
    super::tests::set_wall(fetched);
    let alerts =
        crate::provider::sample_alerts_v02("alerts/live/ocean-shores-several.json", fetched);
    applet.refresh.hold_alerts(Some(alerts.clone()), None);
    applet.open_page(Page::Settings);
    let files = write_denver(&applet);
    let marks = crate::testing::v02::read_tsv("expected/panel/mark.tsv");

    for (index, case) in [
        (5, "steady-new"),
        (6, "off-new"),
        (0, "blink-1-new"),
        (1, "severe-new"),
    ] {
        let row = marks.iter().find(|row| row["case"] == case).unwrap();
        let value = page::ALERT_MARKS[index];
        let task = applet.update(Message::AlertMark(value));
        let sent = run_task(task);
        assert_eq!(rounds_in(&sent), 0, "{case}");
        let written = std::fs::read_to_string(files.join("alert_mark")).unwrap();
        assert_eq!(written, row["setting"], "{case}");
        assert_eq!(
            ron::from_str::<AlertMark>(&written).unwrap(),
            value,
            "{case}"
        );
        assert_eq!(applet.settings_in_force().alert_mark, value, "{case}");
        let shown = applet.settings_view().alert_mark;
        assert_eq!(shown.entries.len(), 7);
        assert_eq!(shown.shown, index, "{case}");
        // The open popup read every alert it held, so the frames are those
        // of the same alerts updated after the popup closed, which no one
        // has read yet.
        applet.send(Message::Pressed(button()));
        let mut updated = alerts.clone();
        for alert in &mut updated.alerts {
            alert.id = format!("{}.{case}", alert.id);
        }
        applet.refresh.hold_alerts(Some(updated), None);
        let mark: serde_json::Value = serde_json::from_str(&row["mark"]).unwrap();
        let frames = applet
            .mark_frames(fetched)
            .expect("a severe alert is active");
        assert_eq!(frames.name(), mark["frames"], "{case}");
        applet.open_page(Page::Settings);
    }
}

/// Denver alone in My places, known to be inside the US, so that it gets
/// the US alerts and the items of the alert mark can be used.
fn us_denver() -> Settings {
    settings_listing(vec![PlaceEntry {
        area: crate::provider::Area::Inside,
        ..denver()
    }])
}

/// `name` as a text that lives as long as the test, as the icons of the
/// view are named.
fn leaked(name: &str) -> &'static str {
    Box::leak(name.to_owned().into_boxed_str())
}

/// The messages that a press at `point` on the drawn item of the alert
/// icon sends, each as the value it carries.
fn pressed_icons(item: &page::AlertIconItem, point: cosmic::iced::Point) -> Vec<AlertIcon> {
    let messages = super::test_page::click(super::settings_ui::alert_icon_item(item), point);
    messages
        .into_iter()
        .map(|message| match message {
            Message::AlertIcon(icon) => icon,
            other => panic!("a press on the item sent {other:?}"),
        })
        .collect()
}

// For each case of the table of the alert icon: the case's files of the
// alert mark and the alert icon (none for `-`) in a test config folder
// under target/, read as at start, with Denver listed when the item of the
// alert mark is enabled and no place when it is greyed. The item shows
// the two entries in order with the case's choice selected, the value
// read applies, and the item is available or not with the case's line.
// For the case's level and weather icon, its pictures are, byte for byte,
// the expected large "!" of their colour and the weather icon with the
// badge of that colour ringed in the dark default; the theme's warning
// icon is badged as the file for nothing to show, as the panel does. Drawn
// on the page, it is the last item of `Alerts`, and a press on the text or
// the picture of each choice sends that choice's value while the item is
// available, and nothing while it is greyed. Sent to an applet
// with the case's settings, each press writes the case's value, or nothing
// while the item is greyed or the value is the one chosen.
#[test]
fn the_alert_icon_item_shows_each_case_of_its_table() {
    crate::i18n::testing::english();
    let rows = crate::testing::v02::read_tsv("expected/settings/alert-icon.tsv");
    assert_eq!(rows.len(), 15);
    let ring = super::ring_colour(&cosmic::Theme::dark());
    assert_eq!(ring, "#1B1B1B");
    let mut compared = 0;
    for (number, row) in rows.iter().enumerate() {
        let case = row["case"].as_str();
        let read = read_alert_files(&format!("alert-icon-item-{number}"), row);
        let listed = match row["mark_enabled"].as_str() {
            "true" => us_denver(),
            _ => Settings::default(),
        };
        let settings = Settings {
            alert_mark: read.alert_mark,
            alert_icon: read.alert_icon,
            ..listed
        };
        let applet = applet_with(settings.clone(), &[]);
        let shown = applet.settings_view();
        assert_eq!(
            shown.alert_mark_item.enabled.to_string(),
            row["mark_enabled"],
            "{case}"
        );
        let mut item = shown.alert_icon.clone();
        assert_eq!(item.entries.join(" | "), row["entries"], "{case}");
        assert_eq!(item.shown.to_string(), row["shown"], "{case}");
        let applied = applet.settings_in_force().alert_icon;
        assert_eq!(format!("{applied:?}"), row["applied"], "{case}");
        assert_eq!(item.available.to_string(), row["available"], "{case}");
        assert_eq!(item.line.clone().unwrap_or_default(), row["line"], "{case}");

        let level = (row["level"] != "-").then(|| Level::from_name(&row["level"]).unwrap());
        let frame = row["frame1"].as_str();
        let icon = if frame.ends_with(".svg") {
            view::Icon::File(leaked(frame))
        } else {
            view::Icon::Theme(leaked(frame))
        };
        item.pictures = page::AlertPictures {
            level,
            file: view::badged_file(icon),
        };
        let [large, badge] = super::settings_ui::alert_icon_pictures(item.pictures, &ring);
        let large_file = format!("expected/icons/large/{}", row["large_picture"]);
        let expected_large = std::fs::read(crate::testing::overlay(&large_file)).unwrap();
        assert!(large == expected_large, "{case}");
        let (file, fill) = row["badge_picture"].split_once(' ').unwrap();
        assert_eq!(item.pictures.file, file, "{case}");
        let expected_badge = crate::icons::badged(crate::icons::bytes(file).unwrap(), fill, &ring);
        assert!(badge == expected_badge, "{case}");

        // The item comes after the line of the alert mark and right before
        // the title of the last group.
        let words: Vec<String> =
            super::test_page::texts_at(settings_page(shown.clone()), super::test_page::page_room())
                .into_iter()
                .map(|(words, _)| words)
                .collect();
        let label = words.iter().position(|w| w == "Alert icon").unwrap();
        let mut item_words = vec!["Alert icon".to_owned()];
        item_words.extend(item.entries.iter().cloned());
        item_words.extend(item.line.iter().cloned());
        assert_eq!(words[label..label + item_words.len()], item_words, "{case}");
        let mark_line = words.iter().position(|w| *w == shown.alert_mark_item.line);
        assert!(mark_line.is_some_and(|line| line < label), "{case}");
        assert_eq!(words[label + item_words.len()], page::DEFAULTS, "{case}");

        let texts = super::test_page::texts_at(
            super::settings_ui::alert_icon_item(&item),
            super::test_page::card_room(),
        );
        for (value, entry) in page::ALERT_ICONS.iter().zip(&item.entries) {
            let sent: &[AlertIcon] = if item.available {
                std::slice::from_ref(value)
            } else {
                &[]
            };
            let on_text = super::test_page::middle_of(&texts, entry);
            assert_eq!(pressed_icons(&item, on_text), sent, "{case}");
            let left = texts.iter().find(|(words, _)| words == entry).unwrap().1.x;
            let on_picture = cosmic::iced::Point::new(
                left - super::settings_ui::ALERT_ICON_GAP - super::settings_ui::ALERT_PICTURE / 2.0,
                on_text.y,
            );
            assert_eq!(pressed_icons(&item, on_picture), sent, "{case}");
        }

        for (value, column) in page::ALERT_ICONS.iter().zip(["press_large", "press_badge"]) {
            let mut applet = applet_with(settings.clone(), &[]);
            applet.open_page(Page::Settings);
            let file = settings_files(&applet).join("alert_icon");
            std::fs::remove_file(&file).ok();
            run_task(applet.update(Message::AlertIcon(*value)));
            let written = std::fs::read_to_string(&file).unwrap_or_else(|_| "-".to_owned());
            assert_eq!(written, row[column], "{case} {column}");
            compared += 1;
        }
    }
    assert_eq!(compared, 30);
}

/// The settings read from a new test config folder `name` under target/
/// that holds the files of the alert mark and the alert icon of a case of
/// the table of the alert icon; a file written `-` in the case is left out.
fn read_alert_files(name: &str, case: &BTreeMap<String, String>) -> Settings {
    let folder = crate::testing::scratch(name);
    std::fs::create_dir_all(&folder).unwrap();
    for key in ["alert_mark", "alert_icon"] {
        if case[key] != "-" {
            std::fs::write(folder.join(key), &case[key]).unwrap();
        }
    }
    Settings::read(&folder).0
}

/// The item of the alert icon of each case of its table, with the case's
/// name: the case's files of the alert mark and the alert icon read from a
/// test config folder under target/, and the item of the alert mark
/// enabled or greyed as the case says.
fn alert_icon_items(test: &str) -> Vec<(String, page::AlertIconItem)> {
    let rows = crate::testing::v02::read_tsv("expected/settings/alert-icon.tsv");
    assert_eq!(rows.len(), 15);
    let mut items = Vec::new();
    for (number, row) in rows.iter().enumerate() {
        let read = read_alert_files(&format!("{test}-{number}"), row);
        let enabled = row["mark_enabled"] == "true";
        let item = page::alert_icon_item(read.alert_icon, read.alert_mark, enabled);
        let case = row["case"].clone();
        assert_eq!(item.shown.to_string(), row["shown"], "{case}");
        assert_eq!(item.available.to_string(), row["available"], "{case}");
        items.push((case, item));
    }
    items
}

// For each case of the table of the alert icon, the drawn item shows two
// round marks of 16 px, one over the other, and a dot of 6 px in the
// middle of the mark of the case's choice alone. The marks and the dot
// have the colours of the toolkit's radio button, selected or not, in the
// dark theme: at full opacity while the item is available, and at half of
// it, as the label, texts and pictures are, while the item is greyed.
#[test]
fn the_round_marks_of_the_alert_icon_select_its_value_and_grey_with_it() {
    use super::settings_ui::{RADIO_DOT, RADIO_SIZE, alert_icon_item, radio_colours};
    crate::i18n::testing::english();
    let theme = cosmic::Theme::dark();
    let mut greyed_cases = 0;
    for (case, item) in alert_icon_items("alert-icon-marks") {
        let alpha = if item.available { 1.0 } else { 0.5 };
        greyed_cases += usize::from(!item.available);
        let faded = |colour: Color| Color {
            a: colour.a * alpha,
            ..colour
        };
        let drawn =
            super::test_page::TestPage::new(alert_icon_item(&item), super::test_page::card_room())
                .draw(&theme);
        let mut marks: Vec<_> = drawn
            .quads
            .iter()
            .filter(|(bounds, ..)| bounds.width == RADIO_SIZE && bounds.height == RADIO_SIZE)
            .collect();
        marks.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
        assert_eq!(marks.len(), 2, "{case} {:?}", drawn.quads);
        assert!(
            marks[0].0.y + RADIO_SIZE <= marks[1].0.y,
            "{case} {marks:?}"
        );
        for (index, (_, fill, border)) in marks.iter().enumerate() {
            let colours = radio_colours(&theme, index == item.shown);
            let cosmic::iced::Background::Color(expected) = colours.background else {
                panic!("the radio is filled with a plain colour");
            };
            assert_eq!(*fill, faded(expected), "{case} {index}");
            assert_eq!(border.color, faded(colours.border_color), "{case} {index}");
            assert_eq!(border.width, colours.border_width, "{case} {index}");
        }
        let dots: Vec<_> = drawn
            .quads
            .iter()
            .filter(|(bounds, ..)| bounds.width == RADIO_DOT && bounds.height == RADIO_DOT)
            .collect();
        assert_eq!(dots.len(), 1, "{case} {:?}", drawn.quads);
        let (dot, colour, _) = dots[0];
        let chosen = marks[item.shown].0;
        assert!(
            (dot.center().x - chosen.center().x).abs() < 0.5
                && (dot.center().y - chosen.center().y).abs() < 0.5,
            "{case} {dot:?} {chosen:?}"
        );
        assert_eq!(
            *colour,
            faded(radio_colours(&theme, true).dot_color),
            "{case}"
        );
    }
    assert!(greyed_cases > 0 && greyed_cases < 15, "{greyed_cases}");
}

// For each case of the table of the alert icon, a screen reader gets the
// drawn item as exactly two buttons, in the order of the choices: each
// named with its choice's text, described by the line under the choices
// that says why the item is greyed, or with no description while it is
// available, and marked as disabled exactly while the item is greyed.
#[test]
fn each_choice_of_the_alert_icon_hands_the_screen_reader_its_text_and_reason() {
    use iced_accessibility::accesskit::Role;
    crate::i18n::testing::english();
    for (case, item) in alert_icon_items("alert-icon-nodes") {
        let page = super::test_page::TestPage::new(
            super::settings_ui::alert_icon_item(&item),
            super::test_page::card_room(),
        );
        let tree = page.ui.a11y_nodes(cosmic::iced::mouse::Cursor::Unavailable);
        let buttons: Vec<(Option<String>, Option<String>, bool)> = tree
            .root()
            .iter()
            .chain(tree.children())
            .map(|node| node.node())
            .filter(|node| node.role() == Role::Button)
            .map(|node| {
                (
                    node.label().map(str::to_owned),
                    node.description().map(str::to_owned),
                    node.is_disabled(),
                )
            })
            .collect();
        let expected: Vec<_> = item
            .entries
            .iter()
            .map(|entry| (Some(entry.clone()), item.line.clone(), !item.available))
            .collect();
        assert_eq!(buttons, expected, "{case}");
    }
}

// The Denver applet with the Dallas Freeze Warning not read and a blink of
// 2 s, so that the mark blinks the large "!". A press on `Small badge` on
// the settings page writes `Badge` and applies at once: the mark's choice
// is the badge, which the panel shows steady while the open popup counts
// the alert as read. Once the popup is closed and a new alert comes at
// 10 s, the blink alternates the badged icon with the plain one: badged at
// 10 s and 11 s, plain at 12 s, badged at 14 s. A press on `Large "!"`
// writes `Large` the same way, and the next new alert, at 20 s, blinks the
// "!". With a steady mark the item is greyed, and a press on either choice
// writes nothing and changes nothing, nor does one with the popup closed.
#[test]
fn a_choice_of_the_alert_icon_applies_to_the_blink_at_once() {
    use super::tests::{at, denver_applet, drawn_frame, set_wall};
    let start = at("2026-11-24T20:36:49Z");
    let (mut applet, _) = denver_applet();
    set_wall(start);
    watched(&mut applet, us_denver());
    run_task(applet.write_key(KeyWrite::AlertMark(AlertMark::Blink(2))));
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", start);
    applet.refresh.hold_alerts(Some(alerts.clone()), None);
    let frame_at = |applet: &mut Sundog, second: i64| {
        set_wall(start.plus(second));
        applet.send(Message::Blink);
        drawn_frame(applet)
    };
    assert_eq!(frame_at(&mut applet, 0), Frame::Large);
    let file = settings_files(&applet).join("alert_icon");
    for (second, value, text, frame) in [
        (10, AlertIcon::Badge, "Badge", Frame::Badged),
        (20, AlertIcon::Large, "Large", Frame::Large),
    ] {
        set_wall(start.plus(second - 1));
        applet.open_page(Page::Settings);
        assert!(applet.settings_view().alert_icon.available, "{value:?}");
        run_task(applet.update(Message::AlertIcon(value)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        assert_eq!(applet.settings_in_force().alert_icon, value);
        let mark = view::mark_at(&applet.refresh.view_state(), start.plus(second - 1));
        let mark = mark.expect("the alert is active");
        assert_eq!(mark.alert_icon, value);
        assert_eq!(mark.frames, view::Frames::Steady);
        assert_eq!(frame_at(&mut applet, second - 1), Frame::Badged);

        applet.send(Message::Pressed(button()));
        assert!(applet.popup.surface().is_none());
        let mut updated = alerts.clone();
        for alert in &mut updated.alerts {
            alert.id = format!("{}.{second}", alert.id);
        }
        set_wall(start.plus(second));
        applet.refresh.hold_alerts(Some(updated), None);
        for (after, shown) in [(0, frame), (1, frame), (2, Frame::Plain), (4, frame)] {
            let drawn = frame_at(&mut applet, second + after);
            assert_eq!(drawn, shown, "{value:?} {after} s after the alert");
        }
    }

    run_task(applet.update(Message::AlertIcon(AlertIcon::Badge)));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Large");
    run_task(applet.write_key(KeyWrite::AlertMark(AlertMark::Steady)));
    applet.open_page(Page::Settings);
    assert!(!applet.settings_view().alert_icon.available);
    for value in page::ALERT_ICONS {
        run_task(applet.update(Message::AlertIcon(value)));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Large");
        assert_eq!(applet.settings_in_force().alert_icon, AlertIcon::Large);
    }
}

/// The applet showing the alert case `several` of the 0.2 view cases at
/// Ocean Shores, whose forecast names the zone of the case, with the popup
/// open on the forecast page.
fn ocean_shores_applet(clock: ClockSetting) -> (Sundog, serde_json::Value) {
    let input = crate::testing::v02::expected("expected/alerts/view/several.json")["input"].clone();
    let mut model = crate::provider::sample_model();
    model.time_zone = Some(input.text("time_zone").to_owned());
    let settings = Settings {
        latitude: Some(46.97),
        longitude: Some(-124.16),
        clock,
        ..Settings::default()
    };
    let mut applet = applet_showing(model, settings);
    applet.wall = super::tests::test_wall;
    super::tests::set_wall(input.time("now"));
    let alerts = alerts_of(&input).expect("the case has alerts");
    applet.refresh.hold_alerts(Some(alerts), None);
    applet.open_page(Page::Forecast);
    (applet, input)
}

/// Sends `choice` as the user makes it, on the settings page, which is the
/// only page that takes it, and goes back to the page shown before.
fn choose_on_settings(applet: &mut Sundog, choice: Message) {
    let shown = applet.popup.surface().expect("the popup is open").page;
    applet.send(Message::Show(Page::Settings));
    applet.send(choice);
    applet.send(Message::Show(shown));
}

/// Whether the alert block of the open popup equals the alert block of
/// the view case `name`, field by field; the differences otherwise.
fn alert_block_differences(applet: &Sundog, name: &str) -> Vec<String> {
    let case = crate::testing::v02::expected(&format!("expected/alerts/view/{name}.json"));
    let got = crate::testing::to_json(&super::tests::page_of(applet).alerts);
    let mut out = Vec::new();
    crate::testing::differences(&got, &case["alerts"], "$", &mut out);
    out
}

// With the clock set to 24 hours, the alert cards of the open popup equal
// the view case `several-24-hour` field by field, and with 12 hours the
// case `several`. A change of the setting while the popup is open changes
// the times at the next computation of the page. With the clock on the
// system's, the panel clock's switch decides: when its watch reports the
// 24-hour clock, the cards are those of `several-24-hour` with no restart
// and no round, and when it reports 12 hours again, those of `several`.
#[test]
fn the_alert_times_follow_the_clock_setting() {
    let (mut applet, input) = ocean_shores_applet(ClockSetting::TwentyFourHour);
    assert_eq!(input["clock"], "12");
    assert_eq!(
        alert_block_differences(&applet, "several-24-hour"),
        Vec::<String>::new()
    );
    choose_on_settings(&mut applet, Message::Clock(ClockSetting::TwelveHour));
    assert_eq!(
        alert_block_differences(&applet, "several"),
        Vec::<String>::new()
    );
    choose_on_settings(&mut applet, Message::Clock(ClockSetting::TwentyFourHour));
    assert_eq!(
        alert_block_differences(&applet, "several-24-hour"),
        Vec::<String>::new()
    );

    let (mut applet, _) = ocean_shores_applet(ClockSetting::System);
    assert_eq!(
        alert_block_differences(&applet, "several"),
        Vec::<String>::new()
    );
    applet.send(Message::PanelClock(PanelClock(texts::Clock::TwentyFour)));
    assert!(applet.refresh.idle());
    assert_eq!(
        alert_block_differences(&applet, "several-24-hour"),
        Vec::<String>::new()
    );
    applet.send(Message::PanelClock(PanelClock(texts::Clock::Twelve)));
    assert_eq!(
        alert_block_differences(&applet, "several"),
        Vec::<String>::new()
    );
}

// With a severe alert active for the place, whose cards the forecast page
// shows first, the settings page that the applet draws has, under the top
// row with `Back`, its six group titles in order and no alert card, so
// that `My places` is the first text of its body. The coordinates field
// is empty each time the page is shown, after a text was typed and the
// page left, and is emptied after a place that it adds; the search field
// keeps its text when the page is shown again.
#[test]
fn the_page_has_its_groups_first_and_an_empty_field() {
    let (mut applet, _) = ocean_shores_applet(ClockSetting::TwelveHour);
    applet.send(Message::Show(Page::Settings));
    assert!(super::tests::page_of(&applet).alerts.shown);
    let drawn: Vec<String> =
        super::tests::sizes_in(applet.popup_content(Page::Settings), CONTENT_WIDTH)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
    assert_eq!(
        drawn[..3],
        ["Back", popup::SETTINGS, GROUPS[0]],
        "{drawn:?}"
    );
    // The popup shows only the top of the page, so the whole body, laid
    // out alone, gives the order of the groups.
    let body: Vec<String> = super::tests::sizes_in(
        settings_ui::settings_body(applet.settings_view()).into(),
        CONTENT_WIDTH,
    )
    .into_iter()
    .map(|(text, _)| text)
    .collect();
    let titles: Vec<&str> = body
        .iter()
        .map(String::as_str)
        .filter(|text| GROUPS.contains(text))
        .collect();
    assert_eq!(titles, GROUPS, "{body:?}");

    applet.send(Message::SearchInput("Den".to_owned()));
    applet.send(Message::CoordinatesInput("39.74, -104.99".to_owned()));
    applet.send(Message::Show(Page::Forecast));
    applet.send(Message::Show(Page::Settings));
    let shown = applet.settings_view();
    assert_eq!(shown.coordinates_field, "");
    assert_eq!(shown.search_field, "Den");

    assert!(add_typed(&mut applet, "39.74, -104.99").is_some());
    assert_eq!(applet.settings_view().coordinates_field, "");
}

/// The room between two laid-out parts that sit side by side or one under
/// the other.
pub(super) fn gap_after(first: Rectangle, second: Rectangle, across: bool) -> f32 {
    if across {
        second.x - (first.x + first.width)
    } else {
        second.y - (first.y + first.height)
    }
}

/// The padding of `node` around its only child: top, right, bottom, left.
pub(super) fn padding_of(node: &cosmic::iced::core::layout::Node) -> [f32; 4] {
    let (outer, inner) = (node.bounds(), node.children()[0].bounds());
    [
        inner.y,
        outer.width - inner.x - inner.width,
        outer.height - inner.y - inner.height,
        inner.x,
    ]
}

// The settings page with two places, one result of a search, and then a
// search message and a coordinates message, is measured part by part
// without drawing it. The top row sits 12 px over its divider and the
// body 12 px under it, with `Back` 8 px from the title and its glyph 4 px
// from its word. A group title has no room above when it is the first
// part of the body and 24 px above otherwise, 8 px under it and 4 px in.
// Every row of a card is padded 12 px at the top and the bottom and 16 px
// at both sides, the parts of a row of My places are 12 px apart, and the
// note under the units has 8 px above it. In `Add a place` the field rows
// are padded 12 by 16 px with a field 8 px from its button, the result
// list 4 px at the sides and 8 px under it, a result 8 by 12 px with its
// glyph 16 px in, as the text of every row is, and the attribution and
// the messages 16 px at the sides and 12 px under them. Every mismatch is
// listed at once, so that a change of the spacing shows all it moves.
#[test]
fn the_settings_page_and_its_rows_have_the_room_of_the_spacing_scale() {
    use cosmic::iced::core::layout::Node;

    let places = vec![
        denver(),
        PlaceEntry {
            name: None,
            latitude: 32.78,
            longitude: -96.8,
            ..PlaceEntry::default()
        },
    ];
    let applet = applet_with(
        Settings {
            places,
            ..denver_settings()
        },
        &[],
    );
    let mut shown = applet.settings_view();
    shown.results = vec![("Leadville".to_owned(), "39.25, -106.29".to_owned())];
    assert_eq!(shown.places.len(), 2);

    let mut wrong = Vec::new();
    let mut check = |what: &str, got: f32, want: f32| {
        if (got - want).abs() > 0.01 {
            wrong.push(format!("{what}: {got}, not {want}"));
        }
    };

    let frame = layout_in(settings_page(shown.clone()), CONTENT_WIDTH);
    let [top, divider, body] = [0, 1, 2].map(|n| frame.children()[n].bounds());
    check("top row to divider", gap_after(top, divider, false), 12.0);
    check("divider to body", gap_after(divider, body, false), 12.0);
    let top_row = &frame.children()[0];
    let back = top_row.children()[0].bounds();
    let title = top_row.children()[1].bounds();
    check("Back to the title", gap_after(back, title, true), 8.0);
    let back_parts = leaves(&top_row.children()[0]);
    check(
        "Back's glyph to its word",
        gap_after(back_parts[0], back_parts[1], true),
        4.0,
    );

    let body = layout_in(
        settings_ui::settings_body(shown.clone()).into(),
        CONTENT_WIDTH,
    );
    let parts = body.children();
    assert_eq!(parts.len(), 2 * shown.groups.len());
    for (index, title) in shown.groups.iter().enumerate() {
        let [above, _, under, inset] = padding_of(&parts[2 * index]);
        let first = index == 0;
        check(
            &format!("above {title}"),
            above,
            if first { 0.0 } else { 24.0 },
        );
        check(&format!("under {title}"), under, 8.0);
        check(&format!("{title} in"), inset, 4.0);
        let in_card = &parts[2 * index + 1].children()[0];
        if *title == "Add a place" {
            continue;
        }
        let rows: Vec<&Node> = in_card.children().iter().step_by(2).collect();
        let last = rows.len() - 1;
        for (n, row) in rows.into_iter().enumerate() {
            let [top, right, bottom, left] = padding_of(row);
            let note = *title == "Units and formats" && n == last;
            check(
                &format!("{title} row {n} top"),
                top,
                if note { 8.0 } else { 12.0 },
            );
            check(&format!("{title} row {n} bottom"), bottom, 12.0);
            check(&format!("{title} row {n} left"), left, 16.0);
            if !note {
                check(&format!("{title} row {n} right"), right, 16.0);
            }
            if *title == "My places" {
                let items = row.children()[0].children()[0].children();
                let [mark, lines, delete] = [0, 1, 2].map(|n| items[n].bounds());
                check("mark to the lines", gap_after(mark, lines, true), 12.0);
                check("lines to delete", gap_after(lines, delete, true), 12.0);
            }
        }
    }

    let add_place = |shown: &SettingsView| layout_in(settings_ui::add_place(shown), CONTENT_WIDTH);
    let field_row = |check: &mut dyn FnMut(&str, f32, f32), name: &str, node: &Node| {
        let [top, right, bottom, left] = padding_of(node);
        check(&format!("{name} top"), top, 12.0);
        check(&format!("{name} bottom"), bottom, 12.0);
        check(&format!("{name} left"), left, 16.0);
        check(&format!("{name} right"), right, 16.0);
        let items = node.children()[0].children();
        check(
            &format!("{name} field to button"),
            gap_after(items[0].bounds(), items[1].bounds(), true),
            8.0,
        );
    };
    let message = |check: &mut dyn FnMut(&str, f32, f32), name: &str, node: &Node| {
        let [top, _, bottom, left] = padding_of(node);
        check(&format!("{name} top"), top, 0.0);
        check(&format!("{name} bottom"), bottom, 12.0);
        check(&format!("{name} left"), left, 16.0);
    };
    // A text narrower than its line leaves room at its right that is not
    // padding, so the right side of a text's padding is read from the
    // constant the view pads it with.
    check("message right", settings_ui::MESSAGE_PADDING[1], 16.0);
    check("units note right", settings_ui::NOTE_PADDING[1], 16.0);

    let group = add_place(&shown);
    let parts = group.children();
    assert_eq!(parts.len(), 6);
    field_row(&mut check, "search row", &parts[0]);
    let [top, right, bottom, left] = padding_of(&parts[1]);
    check("results top", top, 0.0);
    check("results left", left, 4.0);
    check("results right", right, 4.0);
    check("results bottom", bottom, 8.0);
    // A result's padding is one value for both sides, so its left side
    // stands for its right.
    let result = &parts[1].children()[0].children()[0];
    let [top, _, bottom, left] = padding_of(result);
    check("result top", top, 8.0);
    check("result bottom", bottom, 8.0);
    check("result sides", left, 12.0);
    let glyph = leaves(&group)
        .into_iter()
        .find(|leaf| leaf.y >= parts[1].bounds().y)
        .unwrap();
    check("a result's glyph in", glyph.x, 16.0);
    message(&mut check, "attribution", &parts[2]);
    field_row(&mut check, "coordinates row", &parts[3]);
    // The item of the source of new places is a row of the card like any
    // item, under a divider.
    let [top, _, bottom, left] = padding_of(&parts[5]);
    check("new places top", top, 12.0);
    check("new places bottom", bottom, 12.0);
    check("new places left", left, 16.0);

    shown.results.clear();
    shown.search_message = Some("No places found".to_owned());
    shown.coordinates_message = Some("Type the latitude, then the longitude");
    let group = add_place(&shown);
    let parts = group.children();
    assert_eq!(parts.len(), 7);
    message(&mut check, "search message", &parts[1]);
    message(&mut check, "coordinates message", &parts[4]);

    assert!(wrong.is_empty(), "{wrong:#?}");
}

// With the dark and the light theme of libcosmic, the search and the
// coordinates field are rounded fully, in the component colour of the
// card, with no border until they have the keyboard and then a 1 px border
// in the accent colour. The search field starts with the glyph `search`,
// which the coordinates field does not have, and the texts of `Search` and
// `Add` are drawn at 13 px semibold.
#[test]
fn the_fields_and_their_buttons_have_the_look_of_the_page() {
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let colours = theme.cosmic();
        let component = cosmic::iced::Background::Color(
            colours.primary(theme.transparent).component.base.into(),
        );
        let round: cosmic::iced::border::Radius = colours.corner_radii.radius_xl.into();
        for focused in [false, true] {
            let look = settings_ui::field_appearance(&theme, focused);
            assert_eq!(look.background, component, "{focused}");
            assert_eq!(look.border_radius, round, "{focused}");
        }
        let plain = settings_ui::field_appearance(&theme, false);
        assert_eq!(plain.border_width, 0.0);
        let focused = settings_ui::field_appearance(&theme, true);
        assert_eq!(focused.border_width, settings_ui::FIELD_BORDER);
        assert_eq!(focused.border_width, 1.0);
        assert_eq!(focused.border_color, Color::from(colours.accent_color()));
    }

    let mut applet = applet_with(denver_settings(), &[]);
    applet.open_page(Page::Settings);
    let shown = applet.settings_view();
    let group = layout_in(settings_ui::add_place(&shown), CONTENT_WIDTH);
    let rows = group.children();
    let (search, coordinates) = (leaves(&rows[0]), leaves(&rows[2]));
    assert_eq!(
        search.len(),
        coordinates.len() + 1,
        "{search:?} {coordinates:?}"
    );
    // The field lays out its text before its glyph, so the glyph is found
    // by its size, and drawn left of the text.
    let glyphs: Vec<_> = search
        .iter()
        .filter(|leaf| (leaf.width, leaf.height) == (16.0, 16.0))
        .collect();
    assert_eq!(glyphs.len(), 1, "{search:?}");
    assert!(glyphs[0].x < search[0].x, "{search:?}");
    assert!(
        coordinates
            .iter()
            .all(|leaf| (leaf.width, leaf.height) != (16.0, 16.0)),
        "{coordinates:?}"
    );

    let semibold = cosmic::iced::Font {
        weight: settings_ui::BUTTON_WEIGHT,
        ..cosmic::font::default()
    };
    assert_eq!(semibold, cosmic::font::semibold());
    let drawn = super::alerts::tests::texts_in(settings_ui::add_place(&shown), CONTENT_WIDTH);
    for label in [crate::settings::SEARCH, crate::settings::ADD] {
        let found: Vec<_> = drawn.iter().filter(|d| d.content == label).collect();
        assert_eq!(found.len(), 1, "{label}");
        assert_eq!(found[0].size, 13.0, "{label}");
        assert_eq!(found[0].font, semibold, "{label}");
    }
}

/// The names of the sequences of My places.
const SEQUENCES: [&str; 8] = [
    "from-0.1-config",
    "no-place",
    "three-places",
    "full",
    "broken-file",
    "bad-entries",
    "current-not-listed",
    "current-not-listed-add",
];

// Each sequence of My places from its start files: the entries of the
// `places` file as read (none for a missing or broken file, which takes
// the empty list with one log line), then the list that the page shows,
// with the current place first when no entry has its place text, entries
// off the globe and second entries of a place text left out, and its
// rows with their titles, second lines and the mark of the current place.
// The empty list shows its note instead of rows.
#[test]
fn each_sequence_reads_its_list_and_shows_its_rows() {
    for name in SEQUENCES {
        let case = crate::testing::v02::expected(&format!("expected/settings/places/{name}.json"));
        let (settings, problems) = start_of("places-rows", name, &case["start"]);
        let broken = problems.iter().any(|p| p.starts_with("setting places:"));
        let read = &case["read"];
        if read.is_null() {
            assert!(settings.places.is_empty(), "{name}");
            assert!(broken, "{name}: {problems:?}");
        } else {
            assert!(!broken, "{name}: {problems:?}");
            crate::testing::assert_matches_expected(&list_value(&settings.places), read);
        }

        let mut applet = applet_with(settings.clone(), &[]);
        applet.open_page(Page::Settings);
        let initial = &case["initial"];
        let list = crate::places::my_places(&settings);
        crate::testing::assert_matches_expected(&list_value(&list), &initial["places"]);
        let shown = applet.settings_view();
        let rows = crate::testing::to_json(&shown.places);
        assert_eq!(rows, initial["rows"], "{name}");
        let empty = list.is_empty();
        assert_eq!(shown.places_note.is_some(), empty, "{name}");
    }
}

/// What one step of a sequence of My places did: the keys whose files its
/// task wrote, in the order of a write, whether the place changed, and
/// whether a round ran.
struct Stepped {
    keys: Vec<&'static str>,
    place_changed: bool,
    round: bool,
}

/// The keys that an action on My places can write, in the order of a
/// write.
const PLACE_KEYS: [&str; 4] = ["places", "latitude", "longitude", "place_name"];

/// Does one step of a sequence of My places on the open page. A press on
/// a result, on `Add`, on a row or on a delete button is sent through the
/// update as its message, and the task that the update returns is run to
/// its end, as the toolkit would. The applet's settings folder is emptied
/// first, so that the files there afterwards are the keys that the step
/// wrote, even a key written with the value it already had.
fn step(applet: &mut Sundog, step: &serde_json::Value) -> Stepped {
    let folder = settings_files(applet);
    delete_key_files(&folder);
    let before = place_text(applet);
    let task = step_task(applet, step);
    let place_changed = place_text(applet) != before;
    let sent = run_task(task);
    Stepped {
        keys: PLACE_KEYS
            .into_iter()
            .filter(|key| folder.join(key).exists())
            .collect(),
        place_changed,
        round: rounds_in(&sent) > 0,
    }
}

/// The search result that a step `add_result` of a sequence presses, from
/// the label and the coordinates in the argument of the step.
#[track_caller]
pub(super) fn result_of(arg: &serde_json::Value) -> geocoder::GeoResult {
    let label = arg.text("label");
    found_at(
        label,
        label,
        arg.number("latitude"),
        arg.number("longitude"),
    )
}

/// The task that the update returns for one step of a sequence of My
/// places. A name from the place nearby comes with a forecast, not a
/// press, so that step does what the update does when one arrives.
fn step_task(applet: &mut Sundog, step: &serde_json::Value) -> Task<Message> {
    let arg = step["arg"].clone();
    let index = || arg.as_u64().unwrap() as usize;
    match step.text("action") {
        "add_result" => {
            show_results(applet, vec![result_of(&arg)]);
            applet.update(Message::Choose(0))
        }
        "add_typed" => {
            let typed = arg.as_str().unwrap().to_owned();
            applet.send(Message::CoordinatesInput(typed));
            applet.update(Message::AddCoordinates)
        }
        "choose" => {
            let press = choose_row(applet, index());
            applet.update(press)
        }
        "remove" => {
            let press = remove_row(applet, index());
            applet.update(press)
        }
        "nearby" => {
            let nearby = arg.as_str().unwrap().to_owned();
            let applied = applet.act_on_places(crate::places::Action::Nearby(nearby));
            applet.write_places(applied)
        }
        other => panic!("unknown action {other}"),
    }
}

// Each step of each sequence of My places, from the files of its start,
// with each press sent through the update and its task run: the keys
// whose files the step writes, all in one transaction, a round started
// exactly when the place changed, the message under the coordinates
// field, and after it the list, the current place and the rows. The keys
// written reach the files as the step leaves them. A press on a result
// adds it with its label as its name; a place already listed is made
// current and never added twice; a full list adds nothing and says so;
// removing the current place leaves the first that remains current, or no
// place when none remains.
#[test]
fn each_step_of_each_sequence_writes_its_keys_and_leaves_its_state() {
    for name in SEQUENCES {
        let case = crate::testing::v02::expected(&format!("expected/settings/places/{name}.json"));
        let (settings, _) = start_of("places-steps", name, &case["start"]);
        let mut applet = applet_with(settings, &[]);
        applet.open_page(Page::Settings);
        for (index, want) in case.list("steps").iter().enumerate() {
            let label = format!("{name} step {index} {}", want["action"]);
            let done = step(&mut applet, want);
            let keys = done.keys;
            assert_eq!(serde_json::json!(keys), want["written"], "{label}");
            let changed = done.place_changed;
            assert_eq!(serde_json::json!(changed), want["place_changed"], "{label}");
            // A new place starts its round at once; no place starts none.
            assert_eq!(
                done.round,
                changed && applet.refresh.place().is_some(),
                "{label}"
            );
            let shown = applet.settings_view();
            assert_eq!(
                serde_json::json!(shown.coordinates_message),
                want["message"],
                "{label}"
            );

            let after = &want["after"];
            let settings = applet.settings_in_force().clone();
            let list = crate::places::my_places(&settings);
            crate::testing::assert_matches_expected(&list_value(&list), &after["places"]);
            let current = serde_json::json!({
                "latitude": settings.latitude,
                "longitude": settings.longitude,
                "place_name": settings.place_name,
            });
            let want_current = serde_json::json!({
                "latitude": after["latitude"],
                "longitude": after["longitude"],
                "place_name": after["place_name"],
            });
            crate::testing::assert_matches_expected(&current, &want_current);
            assert_eq!(
                crate::testing::to_json(&shown.places),
                after["rows"],
                "{label}"
            );

            // The files of the keys written hold the state after the step.
            let files = written(&applet);
            if keys.contains(&"places") {
                crate::testing::assert_matches_expected(
                    &list_value(&files.places),
                    &after["places"],
                );
            }
            if keys.contains(&"latitude") {
                let read = serde_json::json!({
                    "latitude": files.latitude,
                    "longitude": files.longitude,
                    "place_name": files.place_name,
                });
                crate::testing::assert_matches_expected(&read, &want_current);
            }
        }
    }
}

/// The fields of the settings page as plain data, in name order.
const SETTINGS_FIELDS: [&str; 21] = [
    "alert_icon",
    "alert_mark",
    "alert_mark_item",
    "alerts_switch",
    "attribution",
    "clock",
    "coordinates_field",
    "coordinates_message",
    "decimal_mark",
    "groups",
    "new_place_source",
    "places",
    "places_note",
    "refresh_choices",
    "refresh_shown",
    "restore",
    "results",
    "search_field",
    "search_message",
    "sources",
    "unit",
];

/// Checks the whole settings page of `applet`, written out as plain data:
/// its fields, the rows and the message that a sequence of My places
/// expects, and each drop-down for the settings that the applet holds now:
/// the unit, the clock and the decimal mark as the table of choices gives
/// them, the refresh interval as the table of intervals gives it, and the
/// alert mark against its seven entries as written in this function.
fn check_settings_page(
    applet: &Sundog,
    rows: &serde_json::Value,
    message: &serde_json::Value,
    label: &str,
) {
    let page = crate::testing::to_json(&applet.settings_view());
    let mut fields: Vec<&str> = page
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    fields.sort();
    assert_eq!(fields, SETTINGS_FIELDS, "{label}");
    assert_eq!(page["places"], *rows, "{label}");
    let empty = rows.as_array().unwrap().is_empty();
    let note = empty.then_some(crate::places::EMPTY);
    assert_eq!(page["places_note"], serde_json::json!(note), "{label}");
    assert_eq!(page["coordinates_message"], *message, "{label}");
    assert_eq!(
        page["groups"],
        serde_json::json!(crate::settings::GROUPS),
        "{label}"
    );
    assert_eq!(page["search_message"], serde_json::Value::Null, "{label}");

    let settings = applet.settings_in_force();
    let system = applet.refresh.system();
    let system_values = [
        (
            "unit",
            ron::to_string(&settings.unit).unwrap(),
            match system.unit {
                crate::units::Unit::Fahrenheit => "fahrenheit",
                crate::units::Unit::Celsius => "celsius",
            },
        ),
        (
            "clock",
            ron::to_string(&settings.clock).unwrap(),
            match system.clock {
                texts::Clock::Twelve => "12",
                texts::Clock::TwentyFour => "24",
            },
        ),
        (
            "decimal_mark",
            ron::to_string(&settings.decimal_mark).unwrap(),
            match system.decimal_mark {
                texts::DecimalMark::Point => "point",
                texts::DecimalMark::Comma => "comma",
            },
        ),
    ];
    let choices = crate::testing::v02::read_tsv("expected/settings/choices.tsv");
    for (key, config, system) in system_values {
        let row = choices
            .iter()
            .find(|r| r["setting"] == key && r["config"] == config && r["system"] == system)
            .unwrap_or_else(|| panic!("{label}: no choice row for {key} {config} {system}"));
        let entries = page[key].texts("entries").join(" | ");
        assert_eq!(entries, row["entries"], "{label}: {key}");
        assert_eq!(
            page[key]["shown"].to_string(),
            row["shown"],
            "{label}: {key}"
        );
    }

    let intervals = crate::testing::v02::read_tsv("expected/settings/intervals.tsv");
    let minutes = settings.refresh_minutes.to_string();
    let row = intervals
        .iter()
        .find(|r| r["config"] == minutes)
        .unwrap_or_else(|| panic!("{label}: no interval row for {minutes}"));
    let offered: Vec<String> = page
        .list("refresh_choices")
        .iter()
        .map(|m| crate::settings::minutes_text(m.as_u64().unwrap() as u32))
        .collect();
    assert_eq!(offered.join(", "), row["options"], "{label}");
    let shown = crate::settings::minutes_text(page.whole("refresh_shown") as u32);
    assert_eq!(shown, row["selected"], "{label}");

    let marks = crate::settings::ALERT_MARKS;
    let mark = marks
        .iter()
        .position(|m| *m == settings.alert_mark)
        .unwrap();
    assert_eq!(
        page["alert_mark"],
        serde_json::json!({
            "entries": [
                "Blink every 1 s",
                "Blink every 2 s",
                "Blink every 3 s",
                "Blink every 4 s",
                "Blink every 5 s",
                "Steady (no blink)",
                "Off",
            ],
            "shown": mark,
        }),
        "{label}"
    );
}

// The whole settings page, written out as plain data, at the start of each
// sequence of My places and after each of its steps: the page has its
// fields and no other, the rows and the message of the sequence, the note
// of an empty list exactly when it has no row, and the unit, the clock, the
// decimal mark and the refresh interval as the tables of choices and
// intervals give them, and the alert mark as its seven entries with the
// one shown, for the settings of that moment.
#[test]
fn the_settings_page_of_each_step_of_each_sequence_is_plain_data() {
    for name in SEQUENCES {
        let case = crate::testing::v02::expected(&format!("expected/settings/places/{name}.json"));
        let (settings, _) = start_of("places-page", name, &case["start"]);
        let mut applet = applet_with(settings, &[]);
        applet.open_page(Page::Settings);
        let none = serde_json::Value::Null;
        check_settings_page(
            &applet,
            &case["initial"]["rows"],
            &none,
            &format!("{name} start"),
        );
        for (index, want) in case.list("steps").iter().enumerate() {
            let label = format!("{name} step {index} {}", want["action"]);
            let _ = step(&mut applet, want);
            check_settings_page(&applet, &want["after"]["rows"], &want["message"], &label);
        }
    }
}

// A forecast for a place added by its coordinates, with no name, arrives
// with the name of a place nearby: the entry takes that name, the list is
// written with it, and `place_name` stays `None`. A second forecast
// changes nothing, since the entry has a name now.
#[test]
fn a_forecast_names_a_typed_place_after_the_place_nearby() {
    let mut model = crate::provider::sample_model();
    model.nearby = Some("West Glacier, MT".to_owned());
    let provider = Counting::new(vec![Ok(()), Ok(())], model.clone());
    let mut applet = new_applet(Refresh::new(provider, None));
    let typed = Settings {
        latitude: Some(48.26),
        longitude: Some(-113.91),
        ..Settings::default()
    };
    let round = applet.first_round(typed, Clocks::read(), model.now);
    let task = applet.update(Message::Done(Box::new(round.run_at(model.now))));
    let settings = applet.settings_in_force().clone();
    assert_eq!(settings.places, [entry("West Glacier, MT", 48.26, -113.91)]);
    assert_eq!(settings.place_name, None);
    let _ = run_task(task);
    assert_eq!(written(&applet).places, settings.places);
    assert!(applet.name_from_nearby().is_none());
}

// In libcosmic's dark theme, where the texts of a card and the texts of
// the background differ in colour, each page is drawn and the colour of
// each muted text and glyph is read back. Inside a card the muted style is
// the card's text colour at alpha 0.7: the forecast cards with their
// headings, tiles, lows and day texts, the rows of My places with their
// delete glyph, the note under the units, the attribution of the search,
// the labels of the About cards, and the lines of a plain alert card.
// Outside every card, and in a tinted alert card, whose text is the
// background's, it is the background's text colour at alpha 0.7: the
// summary of the About page, the error line under the alert cards. The
// glyphs of the menu are not muted: they take the colour of their
// buttons' labels. The glyph of a search result takes the result's text
// colour.
#[test]
fn a_muted_text_takes_the_text_colour_of_the_card_or_page_it_stands_on() {
    crate::i18n::testing::english();
    use crate::applet::tests::{colours_in, denver_page, page_with_alerts};

    let theme = cosmic::Theme::dark();
    let on_card = on_card(&theme);
    let in_card = Color { a: 0.7, ..on_card };
    let on_page = Color {
        a: 0.7,
        ..on_background(&theme)
    };
    assert_ne!(
        in_card, on_page,
        "the dark theme no longer tells them apart"
    );
    let muted_of = |texts: &[(String, Color)]| -> BTreeSet<String> {
        texts
            .iter()
            .filter(|(_, colour)| colour.a == 0.7)
            .map(|(_, colour)| format!("{colour:?}"))
            .collect()
    };
    let colour_of = |texts: &[(String, Color)], words: &str| -> Color {
        texts
            .iter()
            .find(|(drawn, _)| drawn == words)
            .unwrap_or_else(|| panic!("{words:?} is not drawn in {texts:?}"))
            .1
    };
    let only = |colour: Color| BTreeSet::from([format!("{colour:?}")]);

    let shown = denver_page();
    let (texts, glyphs) = colours_in(
        forecast::tests::forecast_page(shown.clone()),
        CONTENT_WIDTH,
        &theme,
    );
    assert_eq!(muted_of(&texts), only(in_card), "{texts:?}");
    let heading = popup::DAYS_TITLE.to_uppercase();
    assert_eq!(colour_of(&texts, &heading), in_card);
    assert!(glyphs.contains(&in_card), "no tile glyph: {glyphs:?}");
    let label = colour_of(&texts, "Settings");
    assert_eq!(label, on_background(&theme));
    assert!(glyphs.contains(&label), "no menu glyph: {glyphs:?}");
    assert!(!glyphs.contains(&on_page), "a muted glyph: {glyphs:?}");

    let applet = applet_with(
        Settings {
            place_name: None,
            ..denver_and_leadville()
        },
        &[],
    );
    let settings = applet.settings_view();
    let attribution = settings.attribution.clone();
    let subtitle = settings.places[1].subtitle.clone();
    let (texts, glyphs) = colours_in(
        settings_ui::settings_body(settings).into(),
        CONTENT_WIDTH,
        &theme,
    );
    assert_eq!(muted_of(&texts), only(in_card), "{texts:?}");
    assert_eq!(colour_of(&texts, &subtitle), in_card);
    assert_eq!(colour_of(&texts, page::FOLLOWS_SYSTEM), in_card);
    assert_eq!(colour_of(&texts, &attribution), in_card);
    assert!(glyphs.contains(&in_card), "no delete glyph: {glyphs:?}");
    assert!(!glyphs.contains(&on_page), "{glyphs:?}");

    let result = settings_ui::result_button(0, "Leadville", "Colorado,United States");
    let (texts, glyphs) = colours_in(result, CONTENT_WIDTH, &theme);
    assert_eq!(colour_of(&texts, "Colorado, United States"), in_card);
    assert_eq!(glyphs, [on_card]);

    let about = applet.about_view();
    let (summary, label) = (about.summary.clone(), about.facts[0].0.clone());
    let (texts, _) = colours_in(about_ui::about_body(about).into(), CONTENT_WIDTH, &theme);
    assert_eq!(colour_of(&texts, &summary), on_page);
    assert_eq!(colour_of(&texts, &label), in_card);

    let mut alerts = page_with_alerts(None).alerts;
    for card in &mut alerts.cards {
        card.expanded = true;
        let (texts, _) = colours_in(alerts::alert_card(card), CONTENT_WIDTH, &theme);
        let expected = match card.tint {
            popup::Tint::Plain => in_card,
            _ => on_page,
        };
        assert_eq!(muted_of(&texts), only(expected), "{:?}", card.tint);
        assert_eq!(colour_of(&texts, &card.when), expected, "{:?}", card.tint);
    }
    assert!(alerts.cards.iter().any(|c| c.tint == popup::Tint::Plain));
    alerts.cards.clear();
    alerts.error = Some("Alerts could not be loaded.".to_owned());
    let (texts, _) = colours_in(alerts::alert_block(&alerts), CONTENT_WIDTH, &theme);
    assert_eq!(colour_of(&texts, "Alerts could not be loaded."), on_page);
}

// My places holds a place with a name, the current one, and a place typed
// as coordinates. In a dark and in a light theme, the title of each row is
// drawn in the card's text colour. A row is a button, and libcosmic's
// transparent button style hands the texts inside it a colour with no
// opacity, so a title that took the button's colour would not show at all.
#[test]
fn the_title_of_each_place_shows_in_the_text_colour_of_the_card() {
    use crate::applet::tests::colours_in;

    let applet = applet_with(
        Settings {
            places: vec![
                named_denver_entry(),
                PlaceEntry {
                    name: None,
                    latitude: 48.26,
                    longitude: -113.91,
                    ..PlaceEntry::default()
                },
            ],
            ..denver_settings()
        },
        &[],
    );
    let titles: Vec<String> = applet
        .settings_view()
        .places
        .iter()
        .map(|row| row.title.clone())
        .collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let page = settings_page(applet.settings_view());
        let (texts, _) = colours_in(page, CONTENT_WIDTH, &theme);
        for title in &titles {
            let drawn = texts.iter().find(|(words, _)| words == title);
            let (_, colour) = drawn.unwrap_or_else(|| panic!("{title} is not drawn: {texts:?}"));
            assert_eq!(*colour, on_card(&theme), "{title}");
        }
    }
}

/// The bounds of a page's scrolling body and of the content inside it, in
/// the layout of the settings or About page, whose body is the third part
/// of the page under its top row and the divider.
fn scrolled_body(node: &cosmic::iced::core::layout::Node) -> (Rectangle, Rectangle) {
    let scrollable = &node.children()[2].children()[0];
    (scrollable.bounds(), scrollable.children()[0].bounds())
}

// The settings page with ten places, and the About page, laid out in the
// popup of no forecast, which is at most 816 px tall, have bodies taller
// than the popup, so their bodies scroll. The content of each body leaves
// free, at its right, the width of the scroll bar and a gap before it, so
// that no card, button or value runs under the bar. The forecast page of
// Denver fits, shows no bar, and its body takes the whole width. With five
// times its tiles it is taller than 816 px, and the popup grows to it
// instead of scrolling it, since the popup's most height is that of the
// forecast page with no alert. With five alert cards above it the page
// is taller than that height, scrolls, and leaves the same room.
#[test]
fn a_scrolling_body_leaves_room_for_the_scroll_bar() {
    let room = CONTENT_WIDTH - crate::applet::tests::SCROLLING_WIDTH;
    let places = ten_places(|name, n| entry(name, 39.0 + n / 10.0, -105.0));
    let applet = applet_with(
        Settings {
            places,
            ..denver_settings()
        },
        &[],
    );
    let cap = crate::window::popup_cap(None);
    let under = |page| crate::applet::tests::layout_under(page, CONTENT_WIDTH, cap);
    let settings = under(settings_page(applet.settings_view()));
    let about = under(about_ui::about_page(applet.about_view()));
    for (page, node) in [("settings", settings), ("About", about)] {
        let (body, content) = scrolled_body(&node);
        assert!(content.height > body.height, "{page} does not scroll");
        assert_eq!(content.width, body.width - room, "{page}");
    }

    let forecast_body = |node: &cosmic::iced::core::layout::Node| {
        let scrollable = &node.children()[0].children()[0].children()[1];
        (scrollable.bounds(), scrollable.children()[0].bounds())
    };
    let mut shown = crate::applet::tests::denver_page();
    let node = layout_in(forecast::tests::forecast_page(shown.clone()), CONTENT_WIDTH);
    let (body, content) = forecast_body(&node);
    assert!(content.height <= body.height, "the folded page scrolls");
    assert_eq!(content.width, body.width);
    let current = shown.current.as_mut().unwrap();
    let tiles = current.tiles.clone();
    for _ in 0..4 {
        current.tiles.extend(tiles.iter().cloned());
    }
    assert!(forecast::tests::cap_of(&shown) > cap);
    let node = layout_in(forecast::tests::forecast_page(shown), CONTENT_WIDTH);
    let (body, content) = forecast_body(&node);
    assert!(content.height <= body.height, "the tall page scrolls");

    let model = crate::provider::sample_model();
    let alerts = crate::applet::tests::page_with_alerts(Some(&model));
    let node = layout_in(forecast::tests::forecast_page(alerts), CONTENT_WIDTH);
    let (body, content) = forecast_body(&node);
    assert!(
        content.height > body.height,
        "the page with alerts does not scroll"
    );
    assert_eq!(content.width, body.width - room);
}

// In each family of the tests, the settings page with its six groups and
// one place, the same page with ten places, and the About page, each laid
// out in the popup of the recorded Denver forecast: the popup's most height
// is that of the Denver page drawn whole in that family with a warning
// line under its place, or 816 px when that is more. Each page's body scrolls exactly when the page drawn
// whole is taller than that, the page with ten places among them, and the
// top row stays at the top of the popup. No text of the settings page or
// of the About page is drawn over another, and the glyphs of each stay
// inside their own lines.
#[test]
fn the_settings_and_about_pages_scroll_exactly_when_taller_than_the_popup() {
    use crate::applet::font_tests::{FAMILIES, assert_close, in_family};
    use crate::applet::tests::{assert_no_text_over_another, layout_under};

    for family in &FAMILIES {
        in_family(
            family,
            "applet::settings_tests::the_settings_and_about_pages_scroll_exactly_when_taller_than_the_popup",
            || {
                let places = ten_places(|name, n| entry(name, 39.0 + n / 10.0, -105.0));
                // The applets read the time of the recorded forecast, so that
                // the Denver page shows its hours as the popup would.
                let mut one = applet_with(named_denver(), &[]);
                let mut ten = applet_with(
                    Settings {
                        places,
                        ..denver_settings()
                    },
                    &[],
                );
                one.wall = || crate::provider::sample_model().now;
                ten.wall = one.wall;
                let shown = one.shown_forecast();
                assert!(shown.current.is_some(), "the popup has no forecast");
                assert!(shown.hourly.len() >= 24, "{} hours", shown.hourly.len());
                let cap = one.popup_cap(&shown);
                let mut plain = shown.clone();
                plain.alerts.shown = false;
                plain
                    .header
                    .warning
                    .get_or_insert_with(|| "Out of date, updated 3 hours ago".to_owned());
                let measured = crate::applet::hours_tests::whole_height(&plain);
                assert_close(cap, measured.max(crate::window::popup_cap(None)));
                assert_close(ten.popup_cap(&ten.shown_forecast()), cap);
                let width = forecast::popup_width(&shown) - 2.0 * POPUP_PADDING;
                let pages = [
                    ("settings", settings_page(one.settings_view())),
                    ("ten places", settings_page(ten.settings_view())),
                    ("About", about_ui::about_page(one.about_view())),
                ];
                let wholes = [
                    settings_page(one.settings_view()),
                    settings_page(ten.settings_view()),
                    about_ui::about_page(one.about_view()),
                ];
                for ((name, page), whole) in pages.into_iter().zip(wholes) {
                    let whole = layout_in(whole, width).size().height + 2.0 * POPUP_PADDING;
                    let node = layout_under(page, width, cap);
                    let (body, content) = scrolled_body(&node);
                    let scrolls = content.height > body.height + 0.5;
                    assert_eq!(scrolls, whole > cap + 0.5, "{name}: {whole} px, {cap} px");
                    if name == "ten places" {
                        assert!(scrolls, "the page with ten places does not scroll");
                    }
                    assert_eq!(node.children()[0].bounds().y, 0.0, "{name}");
                    assert!(
                        node.size().height <= cap - 2.0 * POPUP_PADDING + 0.5,
                        "{name}: {:?}",
                        node.size()
                    );
                }
                assert_no_text_over_another(settings_page(one.settings_view()), width);
                assert_no_text_over_another(about_ui::about_page(one.about_view()), width);
            },
        );
    }
}

// On the settings page with the source list of the first row open, Escape
// closes the list alone and the popup stays open on the settings page; a
// second Escape closes the popup. Escape in the panel window touches
// neither.
#[test]
fn escape_closes_an_open_source_list_before_the_popup() {
    let mut applet = applet_with(named_denver(), &[]);
    applet.open_page(Page::Settings);
    applet.send(Message::SourcePressed(0));
    let source_open = |applet: &Sundog| {
        applet
            .popup
            .opening()
            .and_then(|open| open.settings.open_row())
    };
    assert_eq!(source_open(&applet), Some(0));
    let id = applet.popup.surface().unwrap().id;
    let main = applet.core.main_window_id().unwrap();

    applet.send(Message::Escape(main));
    assert_eq!(source_open(&applet), Some(0));
    applet.send(Message::Escape(id));
    assert_eq!(source_open(&applet), None);
    assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Settings));
    applet.send(Message::Escape(id));
    assert_eq!(applet.popup, Popup::Closed);
}
