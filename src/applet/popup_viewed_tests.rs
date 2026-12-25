//! Tests of what the popup makes read: the recorded sequences of a popup
//! that opens and closes, the tooltip, new alert lists and presses on the
//! cards, replayed through the applet's update function, with the read
//! alerts, the file of the store and the panel's alert mark after each
//! event.
//!
//! A read alert is one whose ID is in the set that `viewed` keeps; the mark
//! blinks while an active alert of the current place is not read.

use super::*;

use super::alert_steps_tests::{card_parts, click_card, drawn_cards, middle};
use super::test_applet::new_applet;
use super::tests::{at, button, run_task, set_wall, show_tooltip, test_wall};
use crate::test_provider::{Almanac, Canned, HOURLY_URL, OUTLOOK_URL, WARNINGS_URL};
use crate::view::tests::mark_value;
use crate::viewed::tests::entries_of;
use cosmic::Application;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// The end of every alert of the replay, far enough ahead that each one
/// stays active through the whole sequence.
const ALERT_END: &str = "2099-01-01T00:00:00Z";

/// One replay: the applet, the transport whose answers the rounds read,
/// the test's wall clock, and the readings of the two system clocks that
/// make each new round due.
struct Replay {
    applet: Sundog,
    transport: Arc<Canned>,
    now: Time,
    clocks: Clocks,
    store: std::path::PathBuf,
}

impl Replay {
    /// An applet with no place yet, whose provider gives alerts, the read
    /// alerts `start` as the store held them at start, and a store in a
    /// fresh folder under the build's own folder.
    fn new(start: Viewed, folder: &str) -> Replay {
        let transport = Canned::new();
        let provider = Arc::new(Almanac::with_warnings(transport.clone()));
        let mut applet = new_applet(Refresh::new(provider, None));
        applet.wall = test_wall;
        applet.refresh.start_viewed(start);
        let store = crate::testing::scratch(folder).join("cache");
        applet.viewed_store = Some(viewed::Store::new(store.clone()));
        let now = at("2026-12-04T18:00:00Z");
        set_wall(now);
        Replay {
            applet,
            transport,
            now,
            clocks: Clocks::read(),
            store,
        }
    }

    /// Hands `message` to the applet as the event loop would: the task it
    /// gives back runs to its end, and each job that ends and each
    /// statement that a press opens comes back to the applet in turn, with
    /// the task of that message run the same way. The write of the read
    /// alerts is one of those tasks, so it has landed on disk on return.
    fn deliver(&mut self, message: Message) {
        let task = self.applet.update(message);
        for (_, message) in run_task(task) {
            if matches!(message, Message::Done(_) | Message::StatementOpened(_)) {
                self.deliver(message);
            }
        }
    }

    /// A reading of the system clocks a day after the last one, so that
    /// the round that the last one ended is due again.
    fn next_clocks(&mut self) -> Clocks {
        let day = Duration::from_secs(86_400);
        self.clocks = Clocks {
            boot: self.clocks.boot + day,
            monotonic: self.clocks.monotonic + day,
        };
        self.clocks
    }

    /// The applet holds a new alert list of `place` with `alerts`, each an
    /// ID and a level: the place becomes the current place if it is not
    /// yet, and a round reads the list an hour after the last one, so that
    /// the kept answer is no longer fresh and the service is asked again.
    fn hold_list(&mut self, place: &str, alerts: &Value) {
        self.now = self.now.plus(3600);
        set_wall(self.now);
        self.transport.set_clock(self.now);
        let body: Vec<String> = alerts
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| {
                let (id, level) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
                format!("{id} {level} {ALERT_END}")
            })
            .collect();
        self.transport.answer(HOURLY_URL, place, "21.5 rain");
        self.transport.answer(OUTLOOK_URL, place, "28.0");
        self.transport.answer(WARNINGS_URL, place, &body.join("\n"));
        let current = self.applet.refresh.place().map(|p| p.text.clone());
        let round = if current.as_deref() == Some(place) {
            let clocks = self.next_clocks();
            self.applet.refresh.poll(clocks).expect("a round is due")
        } else {
            let (latitude, longitude) = place.split_once(',').unwrap();
            let settings = Settings {
                latitude: Some(latitude.parse().unwrap()),
                longitude: Some(longitude.parse().unwrap()),
                ..Settings::default()
            };
            let clocks = self.next_clocks();
            self.applet.first_round(settings, clocks, self.now)
        };
        self.deliver(Message::Done(Box::new(round.run_at(self.now))));
        assert!(self.applet.refresh.alerts().is_some(), "{place}");
    }

    /// A press on the card of the alert `id` in the open popup, on its
    /// title, as the user opens its full statement.
    fn press_card(&mut self, id: &str) {
        let card = drawn_cards(&self.applet)
            .into_iter()
            .find(|card| card.id == id)
            .expect("the card is drawn");
        let parts = card_parts(&card);
        for message in click_card(&card, middle(&parts[1])) {
            self.deliver(message);
        }
    }
}

/// How the replay opens the popup the first time.
#[derive(Clone, Copy, Debug)]
enum FirstOpen {
    /// A press on the panel button, as every later open is too.
    Press,
    /// The start option, which opens the popup when the panel window first
    /// shows, with no press.
    StartOption,
}

/// Replays every sequence of the table, its first open made by `first`,
/// and checks each row after its event.
fn replay_all(first: FirstOpen) {
    let rows = crate::testing::read_tsv("expected/viewed/popup.tsv");
    assert_eq!(rows.len(), 33);
    let mut cases: Vec<&str> = Vec::new();
    let mut replay: Option<Replay> = None;
    let mut opened_once = false;
    for row in &rows {
        let case = row["case"].as_str();
        let label = format!("{first:?} {case} {}", row["step"]);
        let argument: Value = serde_json::from_str(&row["argument"]).unwrap();
        if row["event"] == "start" {
            // The sequence starts from the set its first row holds, as read
            // from the store at start; the table has no write for it.
            let mut start = Viewed::default();
            for entry in entries_of(&serde_json::from_str(&row["viewed"]).unwrap()) {
                start.insert(&entry.id, &entry.place);
            }
            replay = Some(Replay::new(
                start,
                &format!("popup-viewed-{first:?}-{case}"),
            ));
            opened_once = false;
            cases.push(case);
        }
        let run = replay.as_mut().unwrap();
        let file = run.store.join(viewed::FILE_NAME);
        // Each event starts with no file, so that a file after it is a
        // write of that event.
        let _ = std::fs::remove_file(&file);
        match row["event"].as_str() {
            "start" => {}
            "list" => run.hold_list(&row["place"], &argument),
            "popup" => {
                assert!(run.applet.popup.opening().is_none(), "{label}");
                match first {
                    FirstOpen::StartOption if !opened_once => {
                        run.applet.popup = Popup::Starting(Some(Page::Forecast));
                        let main = run.applet.core.main_window_id().unwrap();
                        run.deliver(Message::Opened(main, Size::new(40.0, 36.0)));
                    }
                    _ => run.deliver(Message::Pressed(button())),
                }
                assert!(run.applet.popup.opening().is_some(), "{label}");
                opened_once = true;
            }
            "close" => {
                assert!(run.applet.popup.opening().is_some(), "{label}");
                run.deliver(Message::Pressed(button()));
            }
            "tooltip" => {
                assert!(!show_tooltip(&mut run.applet).is_empty(), "{label}");
            }
            "open" => run.press_card(argument.as_str().unwrap()),
            other => panic!("{label}: no event {other}"),
        }

        let applet = &run.applet;
        let place = applet.refresh.place().map_or(String::new(), |p| p.text);
        assert_eq!(place, row["place"], "place, {label}");
        let popup = if applet.popup.opening().is_some() {
            "open"
        } else {
            "closed"
        };
        assert_eq!(popup, row["popup"], "popup, {label}");
        let viewed = entries_of(&serde_json::from_str(&row["viewed"]).unwrap());
        assert_eq!(applet.refresh.viewed().entries(), viewed, "viewed, {label}");
        let written = if file.exists() { "yes" } else { "no" };
        assert_eq!(written, row["written"], "written, {label}");
        if written == "yes" {
            let file_viewed: Value = serde_json::from_str(&row["file_viewed"]).unwrap();
            let held = viewed::read(&run.store);
            assert_eq!(held.entries(), entries_of(&file_viewed), "file, {label}");
        }
        let state = applet.refresh.view_state();
        if row["event"] != "start" {
            assert_eq!(state.alert_mark, AlertMark::Blink(2), "{label}");
        }
        let mark = view::panel(&state, test_wall()).mark;
        let expected: Value = serde_json::from_str(&row["mark"]).unwrap();
        assert_eq!(mark_value(mark.as_ref()), expected, "mark, {label}");
    }
    assert_eq!(
        cases,
        [
            "open-two",
            "tooltip-only",
            "arrives-while-open",
            "place-while-open",
            "bound-open"
        ]
    );
}

// Each recorded sequence of a popup with the alert mark at its default
// blink, from the read alerts it starts with: alert lists of the current
// place held while the popup is closed and while it is open, the popup
// opened by a press on the panel button and closed by another, the
// tooltip, a press that opens a card's full statement, and a change of
// place while the popup is open. After each event the applet has the
// recorded place, the popup open or closed, the read alerts with their
// places, a file of the store written exactly when the event changed the
// set, holding the recorded entries, and the recorded alert mark. So the
// open makes every active alert of the place read at once and stops the
// blink, a list that arrives while the popup is open is read too, under
// its own place, and the tooltip and the close read nothing.
#[test]
fn each_popup_sequence_gives_its_read_alerts_its_writes_and_its_mark() {
    replay_all(FirstOpen::Press);
}

// The same sequences, with the first open of each made by the start option
// when the panel window first shows, and no press: that open reads the
// active alerts exactly as the press does, with the same writes and marks.
#[test]
fn the_start_option_opens_the_popup_and_reads_the_alerts_as_a_press_does() {
    replay_all(FirstOpen::StartOption);
}
