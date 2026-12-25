//! Tests of the group `Defaults` at the end of the settings page: its row,
//! the question that a press asks and the line after a restore, and what a
//! restore writes to the settings, removes from the cache folder and
//! empties in memory.

use super::*;

use super::test_applet::new_applet;
use super::tests::{at, button, close_surface, run_task, set_wall, settings_files, test_wall};
use crate::disk_cache::DiskCache;
use crate::http::{Response, Transport, TransportError};
use crate::provider::recorded::{
    DENVER, DENVER_ALERTS, LEADVILLE, LEADVILLE_ALERTS, POINTS, denver_now,
};
use crate::test_values::Fields;
use crate::testing::Scenario;
use cosmic::Application;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// The starts of the expected results of a restore: every setting and
/// file present, a new install, broken key files, and no cache folder.
const CASES: [&str; 4] = [
    "everything-set",
    "new-install",
    "broken-files",
    "no-cache-folder",
];

/// The expected results of a restore from the start `name`.
fn case(name: &str) -> Value {
    crate::testing::v02::expected(&format!("expected/settings/restore/{name}.json"))
}

/// The rows of the table of the alert icon around a restore: the start
/// `case` and the text of the key's file in it (`-` for no file), with the
/// value that the restore writes. The key came after the expected results
/// of each start, so it has a table of its own.
fn icon_rows() -> Vec<std::collections::BTreeMap<String, String>> {
    crate::testing::v02::read_tsv("expected/settings/restore-alert-icon.tsv")
}

/// The keys that a restore from the start `name` writes, with their
/// values: those of its expected results and the alert icon as its table
/// gives it for that start with no file of the key.
fn written(name: &str, expected: &Value) -> serde_json::Map<String, Value> {
    let mut written = expected["written"].as_object().unwrap().clone();
    let row = icon_rows()
        .into_iter()
        .find(|row| row["case"] == name && row["start"] == "-")
        .unwrap();
    written.insert("alert_icon".to_owned(), row["written"].clone().into());
    written
}

/// A transport that answers from a scenario that the test keeps, so that
/// the test can read every request sent. When given a pair of channels, it
/// holds the first request for the Denver points until the test lets it
/// go, as a slow server would, and says when that request has arrived.
struct Shared {
    scenario: Arc<Scenario>,
    held: Mutex<Option<(Sender<()>, Receiver<()>)>>,
}

impl Transport for Shared {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        if url == POINTS {
            let held = self.held.lock().unwrap().take();
            if let Some((arrived, release)) = held {
                arrived.send(()).unwrap();
                release.recv().unwrap();
            }
        }
        self.scenario.get(url, headers)
    }
}

/// Every URL of the recorded rounds of Denver and Leadville, with its
/// answer.
fn recorded_pairs() -> Vec<(&'static str, &'static str)> {
    let mut pairs = DENVER.to_vec();
    pairs.push(DENVER_ALERTS);
    pairs.extend(LEADVILLE);
    pairs.push(LEADVILLE_ALERTS);
    pairs
}

/// A test applet whose provider answers from the recorded rounds, with
/// `cache` as its cache folder for the answers and the read alerts, and a
/// config folder of its own. Gives the scenario, which keeps each request.
fn applet_with_cache(
    cache: &Path,
    held: Option<(Sender<()>, Receiver<()>)>,
) -> (Sundog, Arc<Scenario>) {
    let scenario = Arc::new(Scenario::new(&recorded_pairs()));
    let transport = Shared {
        scenario: scenario.clone(),
        held: Mutex::new(held),
    };
    let provider = crate::provider::recorded::provider(Box::new(transport));
    let disk = DiskCache::new(cache.to_owned(), provider.identity());
    let mut applet = new_applet(Refresh::new(provider, Some(disk)));
    applet.viewed_store = Some(viewed::Store::new(cache.to_owned()));
    (applet, scenario)
}

/// A transport for an applet with both providers. It answers the URLs of
/// the recorded rounds from the scenario, and any other URL with a timeout:
/// after a round the applet asks the area of the other places of the list,
/// which have no recorded answer, and a timeout leaves their areas unknown
/// and changes nothing else. Every URL asked is kept, in order.
struct Both {
    scenario: Arc<Scenario>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Transport for Both {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response, TransportError> {
        self.asked.lock().unwrap().push(url.to_owned());
        if recorded_pairs().iter().any(|(known, _)| *known == url) {
            self.scenario.get(url, headers)
        } else {
            Err(TransportError::Network(format!("{url}: timeout")))
        }
    }
}

/// A test applet with both providers, as the real applet has, whose
/// requests are answered by `Both`, with `cache` as its cache folder for
/// the answers of each provider and the read alerts, and a config folder
/// of its own. Gives the list of the URLs it asks.
fn applet_with_both(cache: &Path) -> (Sundog, Arc<Mutex<Vec<String>>>) {
    let scenario = Arc::new(Scenario::new(&recorded_pairs()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let transport = || {
        Box::new(Both {
            scenario: scenario.clone(),
            asked: asked.clone(),
        })
    };
    let providers = crate::provider::Providers::over(transport(), transport());
    let mut applet = new_applet(Refresh::with_providers(providers, Some(cache.to_owned())));
    applet.viewed_store = Some(viewed::Store::new(cache.to_owned()));
    (applet, asked)
}

/// The value of the settings key `key`, as the expected results write it.
fn key_value(settings: &Settings, key: &str) -> Value {
    let value = match key {
        "latitude" => serde_json::to_value(settings.latitude),
        "longitude" => serde_json::to_value(settings.longitude),
        "place_name" => serde_json::to_value(&settings.place_name),
        "places" => serde_json::to_value(&settings.places),
        "unit" => serde_json::to_value(settings.unit),
        "refresh_minutes" => serde_json::to_value(settings.refresh_minutes),
        "clock" => serde_json::to_value(settings.clock),
        "decimal_mark" => serde_json::to_value(settings.decimal_mark),
        // The expected results give the alert mark as the text of its file.
        "alert_mark" => serde_json::to_value(ron::to_string(&settings.alert_mark).unwrap()),
        "alert_icon" => serde_json::to_value(ron::to_string(&settings.alert_icon).unwrap()),
        "new_place_source" => serde_json::to_value(&settings.new_place_source),
        "alerts_with_other_sources" => serde_json::to_value(settings.alerts_with_other_sources),
        _ => panic!("{key} is not a key of the settings"),
    };
    value.unwrap()
}

/// The names in `folder`, or none when there is no such folder.
fn names_in(folder: &Path) -> Option<BTreeSet<String>> {
    let entries = std::fs::read_dir(folder).ok()?;
    Some(
        entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect(),
    )
}

/// The key files of the applet's settings with their texts; none before
/// the first write.
fn key_files(applet: &Sundog) -> Vec<(String, String)> {
    let folder = settings_files(applet);
    let mut files: Vec<(String, String)> = names_in(&folder)
        .unwrap_or_default()
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(folder.join(&name)).unwrap();
            (name, text)
        })
        .collect();
    files.sort();
    files
}

/// A hash of each subscription the applet holds now.
pub(super) fn subscription_hashes(applet: &Sundog) -> Vec<u64> {
    use std::hash::Hasher as _;
    cosmic::iced::advanced::subscription::into_recipes(applet.subscription())
        .iter()
        .map(|recipe| {
            let mut hasher = cosmic::iced::advanced::subscription::Hasher::default();
            recipe.hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// Runs the one subscription that the applet holds now and did not hold
/// when it held `before`, on a paused clock, and gives the time at which
/// it sends its first message, with that message.
pub(super) fn first_message_of_new_subscription(
    applet: &Sundog,
    before: &[u64],
) -> (Duration, Message) {
    use cosmic::iced::futures::StreamExt;
    use std::hash::Hasher as _;

    let mut new: Vec<_> = cosmic::iced::advanced::subscription::into_recipes(applet.subscription())
        .into_iter()
        .filter(|recipe| {
            let mut hasher = cosmic::iced::advanced::subscription::Hasher::default();
            recipe.hash(&mut hasher);
            !before.contains(&hasher.finish())
        })
        .collect();
    assert_eq!(new.len(), 1, "one subscription was added");
    let recipe = new.pop().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    runtime.block_on(async move {
        let start = tokio::time::Instant::now();
        let mut stream = recipe.stream(cosmic::iced::futures::stream::empty().boxed());
        let message = stream.next().await.expect("the timer sends a message");
        (start.elapsed(), message)
    })
}

// The group `Defaults` ends the settings page, and its row shows the texts
// of the expected results in each state: at rest the title, the line
// under it and `Restore…`; after a press the question with `Cancel` and
// `Restore`, with no key written; `Cancel`, `Back` and a close of the
// popup each bring back the row and write nothing. After `Restore` the
// page is still the settings page and shows the line `done`, with a timer
// whose first tick on a paused clock comes after the time of the expected
// results and brings back the row. `Back` while the line shows, and the
// page shown again, show the row. A text in the search field and in the
// coordinates field, and a result list, are as before the restore, and
// the message of a full list is gone.
#[test]
fn the_defaults_row_asks_first_and_says_when_the_defaults_are_back() {
    let expected = case("everything-set");
    assert_eq!(page::GROUPS.last(), Some(&page::DEFAULTS));
    assert_eq!(expected["group"], page::DEFAULTS);
    let views = &expected["views"];
    let row = page::restore_row(page::Restore::Row);
    assert_eq!(Some(row.title.unwrap()), views["row"]["title"].as_str());
    assert_eq!(
        Some(row.subtitle.unwrap()),
        views["row"]["subtitle"].as_str()
    );
    assert_eq!(row.buttons, views["row"].texts("buttons"));
    for (state, name) in [
        (page::Restore::Question, "question"),
        (page::Restore::Done, "done"),
    ] {
        let shown = page::restore_row(state);
        assert_eq!(shown.text, views[name]["text"].as_str());
        assert_eq!(shown.buttons, views[name].texts("buttons"));
        assert_eq!((shown.title, shown.subtitle), (None, None));
    }

    let cache = crate::testing::scratch("restore-row").join("cache");
    let (mut applet, _) = applet_with_cache(&cache, None);
    // Settings that are not the defaults, held in memory only, so that a
    // restore made too early shows in them as well as in the key files.
    let set = Settings {
        refresh_minutes: 30,
        ..crate::refresh::tests::denver_settings()
    };
    let _ = applet.refresh.settings_changed(set.clone(), Clocks::read());
    let state = |applet: &Sundog| applet.settings_view().restore.state;
    // Each message runs with the task that its update gives, as the
    // toolkit would run it, so that a write started too early lands.
    let send = |applet: &mut Sundog, message: Message| {
        run_task(applet.update(message));
    };
    // The question is asked only from the page that draws the row.
    send(&mut applet, Message::RestoreAsked);
    assert_eq!(state(&applet), page::Restore::Row);
    applet.open_page(Page::Settings);
    assert_eq!(state(&applet), page::Restore::Row);
    let at_rest = subscription_hashes(&applet);

    send(&mut applet, Message::RestoreAsked);
    assert_eq!(state(&applet), page::Restore::Question);
    let _ = applet.view();
    send(&mut applet, Message::RestoreCancelled);
    assert_eq!(state(&applet), page::Restore::Row);

    send(&mut applet, Message::RestoreAsked);
    send(&mut applet, Message::Show(Page::Forecast));
    send(&mut applet, Message::Show(Page::Settings));
    assert_eq!(state(&applet), page::Restore::Row);

    send(&mut applet, Message::RestoreAsked);
    let id = applet.popup.surface().unwrap().id;
    close_surface(&mut applet, id);
    assert_eq!(applet.popup.surface(), None);
    applet.open_page(Page::Settings);
    assert_eq!(state(&applet), page::Restore::Row);
    // `Restore` counts only as the answer of a question that is shown.
    send(&mut applet, Message::Restore);
    assert_eq!(state(&applet), page::Restore::Row);
    assert_eq!(key_files(&applet), []);
    assert_eq!(applet.refresh.settings(), Some(&set));
    assert_eq!(subscription_hashes(&applet), at_rest);

    // Texts typed, a result list and the message of a full list.
    applet.send(Message::SearchInput("Leadville".to_owned()));
    applet.send(Message::CoordinatesInput("39.25, -106.29".to_owned()));
    super::settings_tests::show_results(
        &mut applet,
        vec![crate::geocoder::GeoResult {
            id: None,
            name: "Leadville".to_owned(),
            latitude: 39.25,
            longitude: -106.29,
            admin1: None,
            country: None,
            country_code: None,
            timezone: None,
            label: "Leadville, Colorado, United States".to_owned(),
            place: String::new(),
        }],
    );
    // The page as it is after an add that found the list full.
    let full = page::PageEvent::CoordinatesAdded(Ok(page::Adding::Full));
    applet.popup.opening_mut().unwrap().settings.step(full);
    let before = applet.settings_view();
    assert_eq!(before.coordinates_message, Some(places::FULL));

    applet.send(Message::RestoreAsked);
    let task = applet.update(Message::Restore);
    assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Settings));
    let after = applet.settings_view();
    assert_eq!(after.restore.state, page::Restore::Done);
    assert_eq!(after.search_field, before.search_field);
    assert_eq!(after.coordinates_field, before.coordinates_field);
    assert_eq!(after.results, before.results);
    assert_eq!(after.coordinates_message, None);
    let _ = applet.view();
    run_task(task);

    let (shown_for, message) = first_message_of_new_subscription(&applet, &at_rest);
    assert_eq!(shown_for, Duration::from_millis(expected.whole("done_ms")));
    assert!(matches!(message, Message::RestoredShown));
    applet.send(message);
    assert_eq!(state(&applet), page::Restore::Row);
    assert_eq!(subscription_hashes(&applet), at_rest);
    // A late tick, after the row is back, changes nothing.
    applet.send(Message::RestoredShown);
    assert_eq!(state(&applet), page::Restore::Row);

    applet.send(Message::RestoreAsked);
    let task = applet.update(Message::Restore);
    run_task(task);
    assert_eq!(state(&applet), page::Restore::Done);
    applet.send(Message::Show(Page::Forecast));
    applet.send(Message::Show(Page::Settings));
    assert_eq!(state(&applet), page::Restore::Row);
}

// For each start of the expected results, with its key files in a test
// config folder and its files in a test cache folder under target/ (no
// cache folder at all for `no-cache-folder`), and a round of its place
// run before so that the memory cache holds answers: `Restore` writes
// every key, each read back from its file as the value of `written`, the
// alert icon as its own table gives it for the start; the
// cache folder then holds exactly the names of `cache_after`, so none of
// `removed`, or is still missing; the read alerts, the alert list and the
// memory cache are empty; the place changes exactly when `place_changed`;
// no request is sent and no round runs; and the page's state is that of
// `after`. The applet has both forecast providers, so that the files of
// each must go: a restore that removed only those of one provider would
// leave a file of the other in the folder.
#[test]
fn a_restore_writes_every_default_and_removes_the_files_of_each_start() {
    crate::i18n::testing::english();
    for name in CASES {
        let expected = case(name);
        let start = &expected["start"];
        let cache = crate::testing::scratch(&format!("restore-{name}")).join("cache");
        let (mut applet, asked) = applet_with_both(&cache);

        let folder = settings_files(&applet);
        std::fs::create_dir_all(&folder).unwrap();
        for (key, text) in start["config"].as_object().unwrap() {
            if let Some(text) = text.as_str() {
                std::fs::write(folder.join(key), text).unwrap();
            }
        }
        let (settings, _) = Settings::read(&folder);
        let now = Clocks::read();
        let load = applet.refresh.settings_changed(settings, now);
        let second = now.boot.as_secs();
        let wall = denver_now().unix() - second as i64;
        crate::refresh::tests::drive(&mut applet.refresh, load, second, wall);
        assert!(applet.refresh.idle(), "{name}");
        let place_before = applet.refresh.place().map(|p| p.text.clone());
        if place_before.is_some() {
            let kept = recorded_pairs()
                .iter()
                .filter(|(url, _)| applet.refresh.kept(url).is_some())
                .count();
            assert!(kept > 0, "{name}: the round kept no answer");
        }

        // The cache folder as the start gives it, in place of the files of
        // the round.
        if cache.exists() {
            std::fs::remove_dir_all(&cache).unwrap();
        }
        if let Some(names) = start["cache_folder"].as_array() {
            std::fs::create_dir_all(&cache).unwrap();
            for file in names {
                std::fs::write(cache.join(file.as_str().unwrap()), "{}").unwrap();
            }
        }
        let mut viewed = Viewed::default();
        for id in start.texts("viewed") {
            viewed.open(id, place_before.as_deref().unwrap_or("39.74,-104.99"));
        }
        applet.refresh.start_viewed(viewed);

        applet.open_page(Page::Settings);
        let asked_before = asked.lock().unwrap().len();
        applet.send(Message::RestoreAsked);
        let task = applet.update(Message::Restore);
        run_task(task);

        let written = written(name, &expected);
        let (read_back, problems) = Settings::read(&folder);
        assert_eq!(problems, Vec::<String>::new(), "{name}");
        for key in crate::config::KEYS.map(crate::config::Key::name) {
            let value = written
                .get(key)
                .expect("the expected results name every key");
            assert_eq!(&key_value(&read_back, key), value, "{name}: {key}");
        }
        // The file itself, since a `SlowBlink` left over from the older
        // version would read back as the default too.
        let mark_file = std::fs::read_to_string(folder.join("alert_mark")).unwrap();
        assert_eq!(
            Some(mark_file.as_str()),
            written["alert_mark"].as_str(),
            "{name}"
        );
        assert_eq!(mark_file, "Blink(2)", "{name}");
        let choice = applet.settings_view().alert_mark;
        assert_eq!(choice.entries[choice.shown], "Blink every 2 s", "{name}");

        let cache_after: Option<BTreeSet<String>> =
            expected["cache_after"].as_array().map(|names| {
                names
                    .iter()
                    .map(|n| n.as_str().unwrap().to_owned())
                    .collect()
            });
        assert_eq!(names_in(&cache), cache_after, "{name}");
        for file in expected.texts("removed") {
            assert!(!cache.join(file).exists(), "{name}: {file} is still there");
        }

        assert_eq!(expected.texts("viewed_after"), Vec::<&str>::new());
        assert_eq!(applet.refresh.viewed(), &Viewed::default(), "{name}");
        assert_eq!(applet.refresh.alerts(), None, "{name}");
        for (url, _) in recorded_pairs() {
            assert!(applet.refresh.kept(url).is_none(), "{name}: {url} is kept");
        }

        let place_after = applet.refresh.place().map(|p| p.text.clone());
        assert_eq!(
            place_after != place_before,
            expected.flag("place_changed"),
            "{name}"
        );
        assert_eq!(expected["round_started"], false);
        assert!(applet.refresh.idle(), "{name}: a round runs");
        assert!(
            applet.refresh.tick(Clocks::read()).is_none(),
            "{name}: a round is due"
        );
        assert_eq!(
            asked.lock().unwrap().len(),
            asked_before,
            "{name}: a request was sent"
        );

        let after = &expected["after"];
        let held = applet.settings_in_force();
        for key in ["latitude", "longitude", "place_name", "places"] {
            assert_eq!(key_value(held, key), after[key], "{name}: {key}");
        }
        for key in crate::config::KEYS.map(crate::config::Key::name) {
            if let Some(value) = after["settings"].get(key) {
                assert_eq!(&key_value(held, key), value, "{name}: {key}");
            }
        }
        let view = applet.settings_view();
        assert_eq!(view.places.len(), after.list("rows").len());
        assert_eq!(view.places_note, after["note"].as_str(), "{name}");
        assert_eq!(
            serde_json::to_value(view.restore.state).unwrap(),
            after["restore"]
        );
        assert_eq!(applet.popup.surface().map(|p| p.page), Some(Page::Settings));
    }
}

// For each row of the table of the alert icon around a restore: the start
// of the row's case, with its key files in a test config folder and its
// cache folder under target/, and the row's file of the alert icon (none
// for `-`), read and applied before the press. `Restore` writes the row's
// value, the large mark, to the file of the key, which reads back as it
// with no log line, and the settings in force hold it too, whether the
// start had no file, the badge or a broken text. The settings page then
// shows the large mark chosen, with the item greyed and its line.
#[test]
fn a_restore_writes_the_large_alert_icon_from_each_start() {
    crate::i18n::testing::english();
    let rows = icon_rows();
    assert_eq!(rows.len(), 6);
    for (number, row) in rows.iter().enumerate() {
        let name = row["case"].as_str();
        let expected = case(name);
        let start = &expected["start"];
        let cache = crate::testing::scratch(&format!("restore-icon-{number}")).join("cache");
        let (mut applet, _) = applet_with_both(&cache);

        let folder = settings_files(&applet);
        std::fs::create_dir_all(&folder).unwrap();
        for (key, text) in start["config"].as_object().unwrap() {
            if let Some(text) = text.as_str() {
                std::fs::write(folder.join(key), text).unwrap();
            }
        }
        if row["start"] != "-" {
            std::fs::write(folder.join("alert_icon"), &row["start"]).unwrap();
        }
        if cache.exists() {
            std::fs::remove_dir_all(&cache).unwrap();
        }
        if let Some(names) = start["cache_folder"].as_array() {
            std::fs::create_dir_all(&cache).unwrap();
            for file in names {
                std::fs::write(cache.join(file.as_str().unwrap()), "{}").unwrap();
            }
        }
        let (settings, _) = Settings::read(&folder);
        let held = settings.alert_icon;
        let now = Clocks::read();
        let load = applet.refresh.settings_changed(settings, now);
        let second = now.boot.as_secs();
        let wall = denver_now().unix() - second as i64;
        crate::refresh::tests::drive(&mut applet.refresh, load, second, wall);
        assert_eq!(applet.settings_in_force().alert_icon, held, "{row:?}");

        applet.open_page(Page::Settings);
        applet.send(Message::RestoreAsked);
        let task = applet.update(Message::Restore);
        run_task(task);

        let file = std::fs::read_to_string(folder.join("alert_icon")).unwrap();
        assert_eq!(file, row["written"], "{row:?}");
        let (read_back, problems) = Settings::read(&folder);
        assert_eq!(problems, Vec::<String>::new(), "{row:?}");
        assert_eq!(key_value(&read_back, "alert_icon"), row["written"].as_str());
        assert_eq!(
            key_value(applet.settings_in_force(), "alert_icon"),
            row["written"].as_str(),
            "{row:?}"
        );

        // My places is empty after every restore, so the item of the alert
        // icon is greyed with the line that says no place has alerts.
        let item = applet.settings_view().alert_icon;
        let shown: usize = row["shown_after"].parse().unwrap();
        assert_eq!(item.shown, shown, "{row:?}");
        assert_eq!(item.entries[item.shown], "Large \"!\"", "{row:?}");
        assert!(!item.available, "{row:?}");
        assert_eq!(
            item.line.as_deref(),
            Some("No place in My places has alerts."),
            "{row:?}"
        );
    }
}

// A Denver round waits on its first answer, its read alert's write is
// queued and not yet run, when `Restore` is pressed. The restore removes
// the files and sends no request. Then the held answer comes and the round
// ends: nothing of it is written to the cache folder or kept in memory,
// and the older write of the read alerts, run last, does not put their
// file back.
#[test]
fn a_restore_keeps_a_held_answer_and_an_older_write_out_of_the_cache_folder() {
    let cache = crate::testing::scratch("restore-held").join("cache");
    let (arrived, arrival) = channel();
    let (release, released) = channel();
    let (mut applet, scenario) = applet_with_cache(&cache, Some((arrived, released)));
    applet.refresh.start_viewed(Viewed::default());
    applet.wall = test_wall;
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);

    let now = Clocks::read();
    let round = applet.first_round(crate::refresh::tests::denver_settings(), now, denver_now());
    let held = std::thread::spawn(move || round.run_at(denver_now()));
    arrival
        .recv_timeout(Duration::from_secs(5))
        .expect("the Denver round asked for its points");

    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    let id = alerts.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(alerts), None);
    // Opening the popup reads the alert, and the update hands its write
    // back as its task, which the toolkit would run later; it is held here
    // until after the restore.
    let older_write = applet.update(Message::Pressed(button()));
    applet.send(Message::Show(Page::Settings));
    assert!(applet.refresh.viewed().contains(&id));
    assert!(matches!(
        applet.refresh.viewed_state(),
        crate::viewed::State::Read { change: 1, .. }
    ));
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("viewed-alerts.json"), "{}").unwrap();

    let asked = scenario.urls();
    applet.send(Message::RestoreAsked);
    run_task(applet.update(Message::Restore));
    assert!(!cache.join("viewed-alerts.json").exists());
    assert_eq!(scenario.urls(), asked, "the restore sent a request");

    release.send(()).unwrap();
    let late = held.join().unwrap();
    applet.send(Message::Done(Box::new(late)));
    run_task(older_write);

    assert_eq!(names_in(&cache), Some(BTreeSet::new()));
    assert!(applet.refresh.kept(POINTS).is_none());
    assert_eq!(applet.refresh.place(), None);
    assert!(applet.refresh.idle());
    assert_eq!(applet.refresh.viewed(), &Viewed::default());
}
