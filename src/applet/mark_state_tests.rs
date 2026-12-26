//! Tests of the states behind the panel's alert mark: the read alerts and
//! the events they follow, the writes of their file, and the cycle of the
//! blink. Each state is driven through every change it allows and every
//! one it must refuse, first by its own step function and then through the
//! applet, where the applet is the only source of its events.

use super::*;

use super::test_applet::new_applet;
use super::tests::{at, button, set_wall, show_tooltip, test_wall};
use crate::viewed::{Effect, Event, State};
use std::sync::Arc;

/// The place text of the alert lists of most cases.
const HERE: &str = "39.74,-104.99";

/// The place text of another place.
const THERE: &str = "40.02,-105.27";

/// A set of read alerts with `entries`, `[id, place]`, oldest first.
fn set_of(entries: &[(&str, &str)]) -> Viewed {
    let mut set = Viewed::default();
    for (id, place) in entries {
        set.insert(id, place);
    }
    set
}

fn texts(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn opened(place: &str, ids: &[&str]) -> Event {
    Event::PopupOpened {
        place: place.to_owned(),
        ids: texts(ids),
    }
}

fn held(place: &str, ids: &[&str], shown: Option<&[&str]>) -> Event {
    Event::ListHeld {
        place: place.to_owned(),
        ids: texts(ids),
        shown: shown.map(texts),
    }
}

fn statement(id: &str, place: &str) -> Event {
    Event::StatementOpened {
        id: id.to_owned(),
        place: place.to_owned(),
    }
}

fn read(set: Viewed, change: u64) -> State {
    State::Read { set, change }
}

/// The state before the read at start with the events `kept`, as the
/// step function makes it from the start.
fn not_read(kept: Vec<Event>) -> State {
    kept.into_iter().fold(State::default(), |state, event| {
        let (state, effect) = state.step(event);
        assert_eq!(effect, None);
        state
    })
}

// Before the read at start each of the three events that change the set
// is kept, in its order, and nothing is written; the set they make of an
// empty one counts as read meanwhile.
#[test]
fn before_the_read_at_start_each_event_is_kept_and_nothing_is_written() {
    let mut state = State::default();
    let events = [
        opened(HERE, &["a"]),
        held(HERE, &["a", "b"], None),
        statement("b", HERE),
    ];
    for (n, event) in events.iter().enumerate() {
        let (next, effect) = state.step(event.clone());
        assert_eq!(effect, None, "event {n}");
        state = next;
    }
    assert_eq!(
        state,
        State::NotRead {
            kept: events.to_vec(),
            set: set_of(&[("a", HERE), ("b", HERE)]),
        }
    );
}

// A restore before the read at start drops the kept events and empties
// the set as its first change, which removes the file; a read at start
// after it changes nothing.
#[test]
fn a_restore_before_the_read_at_start_removes_the_file_as_change_one() {
    let state = not_read(vec![opened(HERE, &["a"]), statement("b", HERE)]);
    let (state, effect) = state.step(Event::Restore);
    assert_eq!(state, read(Viewed::default(), 1));
    assert_eq!(effect, Some(Effect::Remove(1)));

    let (state, effect) = state.step(Event::ReadAtStart(set_of(&[("x", HERE)])));
    assert_eq!(state, read(Viewed::default(), 1));
    assert_eq!(effect, None);
}

// The read at start finds `x` of here and `y` of there in the file. An
// open of the popup that showed `a` and then a list of here that holds
// only `a` came before it: they are made to the file's set in their order,
// so `a` is added and `x` is dropped, and the result is written as change
// one.
#[test]
fn the_read_at_start_makes_the_kept_events_to_the_file_and_writes_once() {
    let state = not_read(vec![opened(HERE, &["a"]), held(HERE, &["a"], None)]);
    let file = set_of(&[("x", HERE), ("y", THERE)]);
    let (state, effect) = state.step(Event::ReadAtStart(file));
    let expected = set_of(&[("y", THERE), ("a", HERE)]);
    assert_eq!(state, read(expected.clone(), 1));
    assert_eq!(effect, Some(Effect::Write(1, expected)));
}

// A read at start with no kept event, or with kept events that leave the
// file's set as it is, takes the set as change zero and writes nothing,
// since the file holds it already. That holds also when a kept event
// changed the set on its way: an open that added an alert which a list
// held later dropped again ends at the file's set, so nothing is written.
#[test]
fn a_read_at_start_that_nothing_changes_writes_nothing() {
    let file = set_of(&[("a", HERE), ("y", THERE)]);
    let (state, effect) = State::default().step(Event::ReadAtStart(file.clone()));
    assert_eq!(state, read(file.clone(), 0));
    assert_eq!(effect, None);

    let state = not_read(vec![statement("a", HERE), opened(HERE, &["a"])]);
    let (state, effect) = state.step(Event::ReadAtStart(file.clone()));
    assert_eq!(state, read(file.clone(), 0));
    assert_eq!(effect, None);

    let state = not_read(vec![opened(HERE, &["new"]), held(HERE, &["a"], None)]);
    let (state, effect) = state.step(Event::ReadAtStart(file.clone()));
    assert_eq!(state, read(file, 0));
    assert_eq!(effect, None);
}

// Once the set is read, a second read at start of another set changes
// neither the set nor its number and writes nothing, so a late read never
// drops the alerts read since.
#[test]
fn a_second_read_at_start_changes_nothing() {
    let set = set_of(&[("a", HERE)]);
    let (state, effect) = read(set.clone(), 2).step(Event::ReadAtStart(set_of(&[("z", HERE)])));
    assert_eq!(state, read(set, 2));
    assert_eq!(effect, None);
}

// With 100 read alerts, an open of the popup that shows a new one adds it
// last and drops the oldest, as the next change, which is written.
#[test]
fn an_open_that_adds_past_the_bound_drops_the_oldest_and_writes() {
    let ids: Vec<String> = (0..100).map(|n| format!("id-{n}")).collect();
    let mut set = Viewed::default();
    for id in &ids {
        set.insert(id, HERE);
    }
    let (state, effect) = read(set, 4).step(opened(HERE, &["new"]));
    let State::Read { set, change } = &state else {
        panic!("the state is read");
    };
    assert_eq!(*change, 5);
    assert_eq!(set.entries().len(), 100);
    assert!(!set.contains("id-0"));
    assert_eq!(set.entries()[99].id, "new");
    assert_eq!(effect, Some(Effect::Write(5, set.clone())));
}

// With 100 read alerts, an open of the popup that shows a new alert before
// the oldest read one. The new alert goes last and pushes out the oldest,
// which is the one the popup also shows; that one is then added again,
// last, and pushes out the next oldest. Every alert the popup shows stays
// read, so its mark cannot come back while it is on screen, and the open
// is one change, written once.
#[test]
fn an_open_of_a_new_alert_before_the_oldest_keeps_both_read() {
    let mut set = Viewed::default();
    for n in 0..100 {
        set.insert(&format!("id-{n}"), HERE);
    }
    let (state, effect) = read(set, 4).step(opened(HERE, &["new", "id-0"]));
    let State::Read { set, change } = &state else {
        panic!("the state is read");
    };
    assert_eq!(*change, 5);
    let ids: Vec<&str> = set.entries().iter().map(|e| e.id.as_str()).collect();
    let mut expected: Vec<String> = (2..100).map(|n| format!("id-{n}")).collect();
    expected.extend(["new".to_owned(), "id-0".to_owned()]);
    assert_eq!(ids, expected);
    assert_eq!(effect, Some(Effect::Write(5, set.clone())));
}

// With 100 read alerts, an open of the popup that shows 100 new alerts and
// then the 100 read ones. The new ones push out every read one, and the
// read ones then push out every new one, so the set ends as it started.
// Each alert was added on its turn, so the open is still one change and
// the set is written once.
#[test]
fn an_open_that_ends_at_the_set_it_started_from_still_writes() {
    let old: Vec<String> = (0..100).map(|n| format!("id-{n}")).collect();
    let mut set = Viewed::default();
    for id in &old {
        set.insert(id, HERE);
    }
    let start = set.clone();
    let mut shown: Vec<String> = (0..100).map(|n| format!("new-{n}")).collect();
    shown.extend(old.iter().cloned());
    let event = Event::PopupOpened {
        place: HERE.to_owned(),
        ids: shown,
    };
    let (state, effect) = read(set, 4).step(event);
    let State::Read { set, change } = &state else {
        panic!("the state is read");
    };
    assert_eq!(*set, start);
    assert_eq!(*change, 5);
    assert_eq!(effect, Some(Effect::Write(5, start)));
}

// An open of the popup whose active alerts are all read, and one with no
// alert, change nothing and write nothing.
#[test]
fn an_open_with_every_alert_read_or_none_changes_nothing() {
    let set = set_of(&[("a", HERE), ("b", THERE)]);
    for ids in [&["a", "b"][..], &[]] {
        let (state, effect) = read(set.clone(), 3).step(opened(HERE, ids));
        assert_eq!(state, read(set.clone(), 3), "{ids:?}");
        assert_eq!(effect, None, "{ids:?}");
    }
}

// A list of here held while the popup is closed drops the IDs of here it
// no longer holds; one held while it is open also adds its active alerts.
// Each is one change and one write, also when it both drops and adds. A
// list that changes nothing writes nothing.
#[test]
fn a_list_held_is_one_change_and_one_write() {
    let start = set_of(&[("gone", HERE), ("kept", HERE), ("far", THERE)]);

    let (state, effect) = read(start.clone(), 1).step(held(HERE, &["kept"], None));
    let pruned = set_of(&[("kept", HERE), ("far", THERE)]);
    assert_eq!(state, read(pruned.clone(), 2));
    assert_eq!(effect, Some(Effect::Write(2, pruned)));

    let event = held(HERE, &["kept", "new"], Some(&["kept", "new"]));
    let (state, effect) = read(start.clone(), 1).step(event);
    let both = set_of(&[("kept", HERE), ("far", THERE), ("new", HERE)]);
    assert_eq!(state, read(both.clone(), 2));
    assert_eq!(effect, Some(Effect::Write(2, both)));

    let event = held(HERE, &["gone", "kept"], Some(&["kept"]));
    let (state, effect) = read(start.clone(), 1).step(event);
    assert_eq!(state, read(start.clone(), 1));
    assert_eq!(effect, None);

    // An ID of there that a list of here holds takes the place of here.
    let (state, effect) = read(start, 1).step(held(HERE, &["gone", "kept", "far"], None));
    let moved = set_of(&[("gone", HERE), ("kept", HERE), ("far", HERE)]);
    assert_eq!(state, read(moved.clone(), 2));
    assert_eq!(effect, Some(Effect::Write(2, moved)));
}

// An opened statement of an alert that is not read adds it, as the next
// change; one of an alert read already, at another place, keeps it where
// it is and writes nothing.
#[test]
fn an_opened_statement_adds_its_alert_once() {
    let set = set_of(&[("a", THERE)]);
    let (state, effect) = read(set.clone(), 6).step(statement("b", HERE));
    let added = set_of(&[("a", THERE), ("b", HERE)]);
    assert_eq!(state, read(added.clone(), 7));
    assert_eq!(effect, Some(Effect::Write(7, added)));

    let (state, effect) = read(set.clone(), 6).step(statement("a", HERE));
    assert_eq!(state, read(set, 6));
    assert_eq!(effect, None);
}

// A restore empties the set and removes the file as the next change, also
// when the set is empty already, and never writes an empty set.
#[test]
fn a_restore_removes_the_file_as_the_next_change() {
    for set in [set_of(&[("a", HERE)]), Viewed::default()] {
        let (state, effect) = read(set, 8).step(Event::Restore);
        assert_eq!(state, read(Viewed::default(), 9));
        assert_eq!(effect, Some(Effect::Remove(9)));
    }
}

// Before the read at start a statement of `a` is opened; the file lacks
// it. The read keeps `a`, with the file's alerts, and writes the result.
#[test]
fn an_event_before_the_read_at_start_is_not_lost() {
    let state = not_read(vec![statement("a", HERE)]);
    let (state, effect) = state.step(Event::ReadAtStart(set_of(&[("x", THERE)])));
    let expected = set_of(&[("x", THERE), ("a", HERE)]);
    assert_eq!(state, read(expected.clone(), 1));
    assert_eq!(effect, Some(Effect::Write(1, expected)));
}

// Each event that changes the read set, from change 7, gives the write or
// the removal of change 8, never an older number, and the restore gives
// the removal and never a write.
#[test]
fn every_change_after_the_read_is_numbered_one_above_the_last() {
    let start = set_of(&[("a", HERE)]);
    for event in [
        opened(HERE, &["b"]),
        held(HERE, &[], None),
        held(HERE, &["a", "b"], Some(&["b"])),
        statement("b", HERE),
        Event::Restore,
    ] {
        let (state, effect) = read(start.clone(), 7).step(event.clone());
        let number = match effect {
            Some(Effect::Write(number, set)) => {
                assert_ne!(event, Event::Restore);
                assert_eq!(&set, state.set(), "{event:?}");
                number
            }
            Some(Effect::Remove(number)) => {
                assert_eq!(event, Event::Restore);
                number
            }
            None => panic!("{event:?} changes the set"),
        };
        assert_eq!(number, 8, "{event:?}");
        assert_eq!(state.change(), Some(8), "{event:?}");
    }
}

/// The Dallas Freeze Warning of the recorded answers, active at the
/// moment it was fetched, which the test's wall clock is set to.
fn freeze_warning() -> crate::provider::alerts::AlertList {
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);
    crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched)
}

/// An applet at the Denver place whose read at start has not answered:
/// the settings are applied straight to the refresh, as a test does, and
/// neither `Started` nor its stand-in has come.
fn unread_applet() -> Sundog {
    let model = crate::provider::sample_model();
    let provider = crate::refresh::tests::Counting::new(vec![Ok(())], model.clone());
    let mut applet = new_applet(Refresh::new(provider, None));
    applet.wall = test_wall;
    set_wall(model.now);
    let place = crate::refresh::tests::denver_settings();
    let round = applet.first_round(place, Clocks::read(), model.now);
    let _ = applet
        .refresh
        .finished(round.run_at(model.now), Clocks::read());
    assert_eq!(applet.refresh.viewed_state().change(), None);
    applet
}

// With the freeze warning held at Denver and read, the close of the
// popup, the tooltip, an alert error, a change of `alert_mark` and a
// change of place each leave the set as it is and write nothing.
#[test]
fn what_is_no_event_of_the_read_alerts_changes_nothing() {
    let (mut applet, _) = super::tests::denver_applet();
    let warning = freeze_warning();
    let id = warning.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(warning), None);
    let _ = applet.handle(Message::Pressed(button()));
    assert!(applet.refresh.viewed().contains(&id));
    let _ = applet.refresh.take_viewed_effects();
    let read = applet.refresh.viewed_state().clone();

    let unchanged = |applet: &mut Sundog, what: &str| {
        assert_eq!(applet.refresh.viewed_state(), &read, "{what}");
        assert!(applet.refresh.take_viewed_effects().is_empty(), "{what}");
    };
    let _ = applet.handle(Message::Pressed(button()));
    assert!(applet.popup.opening().is_none());
    unchanged(&mut applet, "the close");
    assert!(!show_tooltip(&mut applet).is_empty());
    unchanged(&mut applet, "the tooltip");
    let error = crate::provider::ProviderError::Network;
    applet.refresh.hold_alerts(None, Some(error));
    unchanged(&mut applet, "an alert error");
    let steady = Settings {
        alert_mark: crate::config::AlertMark::Steady,
        ..crate::refresh::tests::denver_settings()
    };
    super::tests::watched(&mut applet, steady);
    unchanged(&mut applet, "a change of alert_mark");
    let other = Settings {
        latitude: Some(40.02),
        longitude: Some(-105.27),
        ..crate::refresh::tests::denver_settings()
    };
    super::tests::watched(&mut applet, other);
    unchanged(&mut applet, "a change of place");
}

// The refresh gives no event for the statement of an alert that the
// current list does not hold, nor for one that it holds but that has
// ended.
#[test]
fn a_statement_of_no_active_alert_of_the_list_is_no_event() {
    let (mut applet, _) = super::tests::denver_applet();
    let warning = freeze_warning();
    let id = warning.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(warning), None);
    let before = applet.refresh.viewed_state().clone();

    applet
        .refresh
        .statement_opened("urn:oid:no-such-alert", test_wall());
    let ended = at("2099-01-01T00:00:00Z");
    assert!(applet.refresh.active_alerts(ended).is_empty());
    applet.refresh.statement_opened(&id, ended);
    assert_eq!(applet.refresh.viewed_state(), &before);
    assert!(applet.refresh.take_viewed_effects().is_empty());
}

// Before the read at start, the freeze warning is held and the popup is
// opened. The mark then reads the set that these events make, so it no
// longer blinks. `Started` with a file that holds an alert of another
// place gives that alert and the warning, written once as change one.
#[test]
fn a_late_start_keeps_the_events_before_it_and_writes_once() {
    let mut applet = unread_applet();
    let warning = freeze_warning();
    let id = warning.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(warning), None);
    let now = test_wall();
    assert_eq!(applet.mark_frames(now), Some(Frames::Blink));
    let _ = applet.handle(Message::Pressed(button()));
    assert_eq!(applet.mark_frames(now), Some(Frames::Steady));
    assert!(applet.refresh.take_viewed_effects().is_empty());

    let file = set_of(&[("far", THERE)]);
    let settings = crate::refresh::tests::denver_settings();
    let _ = applet.handle(Message::Started(settings, file));
    let expected = set_of(&[("far", THERE), (id.as_str(), HERE)]);
    assert_eq!(applet.refresh.viewed(), &expected);
    assert_eq!(
        applet.refresh.take_viewed_effects(),
        vec![Effect::Write(1, expected)]
    );
}

// A restore before the read at start empties the set; a `Started` after
// it, with the warning in the file, leaves the set empty and writes
// nothing.
#[test]
fn a_start_after_a_restore_changes_nothing() {
    let mut applet = unread_applet();
    let warning = freeze_warning();
    let id = warning.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(warning), None);
    let _ = applet.restore_defaults();
    assert_eq!(applet.refresh.viewed_state(), &read(Viewed::default(), 1));

    let file = set_of(&[(id.as_str(), HERE)]);
    let _ = applet.handle(Message::Started(Settings::default(), file));
    assert_eq!(applet.refresh.viewed_state(), &read(Viewed::default(), 1));
    assert!(applet.refresh.take_viewed_effects().is_empty());
}

// When the thread of the read at start fails, the stand-in message with
// the default settings counts as the read of an empty set; the next open
// of the popup is then written.
#[test]
fn a_read_at_start_that_fails_counts_as_an_empty_set() {
    let mut applet = unread_applet();
    let _ = applet.handle(Message::StartFailed(
        crate::refresh::tests::denver_settings(),
    ));
    assert_eq!(applet.refresh.viewed_state(), &read(Viewed::default(), 0));

    let warning = freeze_warning();
    let id = warning.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(warning), None);
    let _ = applet.handle(Message::Pressed(button()));
    let expected = set_of(&[(id.as_str(), HERE)]);
    assert_eq!(
        applet.refresh.take_viewed_effects(),
        vec![Effect::Write(1, expected)]
    );
}

/// The file of the read alerts in `folder`, read back as the applet reads
/// it at start.
fn on_disk(folder: &std::path::Path) -> Viewed {
    crate::viewed::read(folder)
}

/// The path of the file of the read alerts in `folder`.
fn file_in(folder: &std::path::Path) -> std::path::PathBuf {
    folder.join(crate::viewed::FILE_NAME)
}

// The writes of the file, one at a time from the highest number tried. A
// later write replaces the file with the entries that fit it (an alert ID
// up to 1024 bytes, a place text up to 64, so an ID of 1024 bytes goes in
// and one of 1025 or a place of 65 stays out), mode 0600, and moves the
// number; a write that fails, in a folder that cannot be written, logs one
// line, keeps the old file and still moves the number; a write of a change
// that is not later does nothing; a later removal takes the file and moves
// the number; a removal that is not later leaves the file. The write
// refused by a name that is no plain file has a test of its own.
#[test]
fn each_write_and_removal_moves_the_number_of_the_last_change_on_disk() {
    use crate::viewed::Done;
    use std::os::unix::fs::PermissionsExt;
    let folder = crate::testing::scratch("viewed-gate-rows");
    crate::take_logged();

    let longest = "i".repeat(1024);
    let first = set_of(&[
        ("one", HERE),
        ("two", &"x".repeat(65)),
        (&"j".repeat(1025), HERE),
        (&longest, HERE),
    ]);
    let state = Done::default().step(&folder, &Effect::Write(1, first));
    assert_eq!(state, Done(1));
    let kept = set_of(&[("one", HERE), (&longest, HERE)]);
    assert_eq!(on_disk(&folder), kept);
    let mode = std::fs::metadata(file_in(&folder))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(crate::take_logged().is_empty());

    let refused = {
        let _read_only = crate::testing::ReadOnlyFolder::new(&folder);
        Done(1).step(&folder, &Effect::Write(2, set_of(&[("three", HERE)])))
    };
    assert_eq!(refused, Done(2));
    let logged = crate::take_logged();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].starts_with("viewed alerts: not written"));
    assert_eq!(on_disk(&folder), kept);

    for number in [1, 2] {
        let stale = Done(2).step(&folder, &Effect::Write(number, set_of(&[("four", HERE)])));
        assert_eq!(stale, Done(2));
    }
    assert_eq!(on_disk(&folder), kept);

    for number in [1, 2] {
        assert_eq!(Done(2).step(&folder, &Effect::Remove(number)), Done(2));
        assert!(file_in(&folder).exists());
    }

    assert_eq!(Done(2).step(&folder, &Effect::Remove(3)), Done(3));
    assert!(std::fs::symlink_metadata(file_in(&folder)).is_err());
    assert!(crate::take_logged().is_empty());
}

// A write of the store whose name holds a folder, a named pipe or a link to
// a file of the test gives the one log line that says the name is no plain
// file and still moves the number; the entry stays as it was, the folder
// empty, the pipe a pipe, the link with its target, whose bytes do not
// change, and no new file is left beside it. With the name missing, and
// with a plain file there, the write writes the set.
#[test]
fn a_write_over_a_name_that_is_no_plain_file_is_refused() {
    use crate::viewed::{Done, FILE_NAME};
    use std::os::unix::fs::FileTypeExt;
    let root = crate::testing::scratch("viewed-not-plain");
    let target = root.join("target.json");
    std::fs::write(&target, "the bytes of the test").unwrap();
    let refused = "viewed alerts: not written (viewed-alerts.json is not a plain file)";
    let set = set_of(&[("one", HERE)]);
    for case in ["folder", "pipe", "link"] {
        let folder = root.join(case);
        std::fs::create_dir(&folder).unwrap();
        let path = file_in(&folder);
        match case {
            "folder" => std::fs::create_dir(&path).unwrap(),
            "pipe" => crate::testing::make_fifo(&path),
            _ => std::os::unix::fs::symlink(&target, &path).unwrap(),
        }
        crate::take_logged();
        let state = Done(1).step(&folder, &Effect::Write(2, set.clone()));
        assert_eq!(state, Done(2), "{case}");
        assert_eq!(crate::take_logged(), [refused], "{case}");
        assert_eq!(crate::testing::names_in(&folder), [FILE_NAME], "{case}");
        let kind = std::fs::symlink_metadata(&path).unwrap().file_type();
        match case {
            "folder" => assert!(crate::testing::names_in(&path).is_empty()),
            "pipe" => assert!(kind.is_fifo()),
            _ => assert_eq!(std::fs::read_link(&path).unwrap(), target),
        }
        assert_eq!(kind.is_dir(), case == "folder");
        assert_eq!(std::fs::read(&target).unwrap(), b"the bytes of the test");
    }
    for case in ["missing", "plain"] {
        let folder = root.join(case);
        std::fs::create_dir(&folder).unwrap();
        if case == "plain" {
            std::fs::write(file_in(&folder), "an older file").unwrap();
        }
        let state = Done(1).step(&folder, &Effect::Write(2, set.clone()));
        assert_eq!(state, Done(2), "{case}");
        assert_eq!(on_disk(&folder), set, "{case}");
    }
    assert!(crate::take_logged().is_empty());
}

// A write that fails still moves the number, so that an older write that
// waited for its turn cannot land after it. Over a file of an earlier set,
// from Done(0), the write 2 fails in a folder that cannot be written and
// gives Done(2) with one log line. With the folder writable again, the
// write 1 writes nothing and gives Done(2), and the file keeps the bytes it
// held before; then the write 3 writes its set and gives Done(3).
#[test]
fn an_older_write_after_a_failed_newer_one_writes_nothing() {
    use crate::viewed::Done;
    let folder = crate::testing::scratch("viewed-gate-failed");
    crate::viewed::write(&folder, &set_of(&[("zero", HERE)])).unwrap();
    let before = std::fs::read(file_in(&folder)).unwrap();
    crate::take_logged();

    let failed = {
        let _read_only = crate::testing::ReadOnlyFolder::new(&folder);
        Done(0).step(&folder, &Effect::Write(2, set_of(&[("two", HERE)])))
    };
    assert_eq!(failed, Done(2));
    let logged = crate::take_logged();
    assert_eq!(logged.len(), 1, "{logged:?}");

    let late = failed.step(&folder, &Effect::Write(1, set_of(&[("one", HERE)])));
    assert_eq!(late, Done(2));
    assert_eq!(std::fs::read(file_in(&folder)).unwrap(), before);
    let third = set_of(&[("three", HERE)]);
    let state = late.step(&folder, &Effect::Write(3, third.clone()));
    assert_eq!(state, Done(3));
    assert_eq!(on_disk(&folder), third);
    assert!(crate::take_logged().is_empty());
}

// A write of an older change after a newer one reached the disk leaves the
// file of the newer one.
#[test]
fn a_write_of_an_older_change_leaves_the_newer_file() {
    use crate::viewed::Done;
    let folder = crate::testing::scratch("viewed-gate-older");
    let newer = set_of(&[("one", HERE), ("two", HERE)]);
    let state = Done(2).step(&folder, &Effect::Write(3, newer.clone()));
    assert_eq!(state, Done(3));
    let state = state.step(&folder, &Effect::Write(2, set_of(&[("one", HERE)])));
    assert_eq!(state, Done(3));
    assert_eq!(on_disk(&folder), newer);
}

// A removal that fails, because a folder stands at the file's name, logs
// one line and still counts as the change on disk. A write of the set from
// before it, which was still waiting, then writes nothing, even once the
// folder is gone: the ids from before the restore never come back.
#[test]
fn a_removal_that_fails_still_keeps_out_the_writes_before_it() {
    use crate::viewed::Done;
    let folder = crate::testing::scratch("viewed-gate-removal");
    std::fs::create_dir(file_in(&folder)).unwrap();
    crate::take_logged();

    let state = Done(2).step(&folder, &Effect::Remove(4));
    assert_eq!(state, Done(4));
    let logged = crate::take_logged();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].starts_with("viewed alerts: not removed"));

    std::fs::remove_dir(file_in(&folder)).unwrap();
    let state = state.step(&folder, &Effect::Write(3, set_of(&[("one", HERE)])));
    assert_eq!(state, Done(4));
    assert!(std::fs::symlink_metadata(file_in(&folder)).is_err());
    assert!(crate::take_logged().is_empty());
}

// Two threads hand the writes of changes 1 and 2 to one store at the same
// moment, many times over. The store lets one run at a time, so the file
// always ends with the set of change 2, and no write fails on the other's
// half-written file.
#[test]
fn two_writes_at_once_always_leave_the_later_set() {
    let root = crate::testing::scratch("viewed-gate-threads");
    let older = set_of(&[("one", HERE)]);
    let newer = set_of(&[("one", HERE), ("two", HERE)]);
    for round in 0..100 {
        let store = crate::viewed::Store::new(root.join(round.to_string()));
        let start = Arc::new(std::sync::Barrier::new(2));
        let threads: Vec<_> = [
            Effect::Write(1, older.clone()),
            Effect::Write(2, newer.clone()),
        ]
        .into_iter()
        .map(|effect| {
            let (store, start) = (store.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                store.hand(&effect);
                crate::take_logged()
            })
        })
        .collect();
        for thread in threads {
            let logged = thread.join().unwrap();
            assert!(logged.is_empty(), "round {round}: {logged:?}");
        }
        assert_eq!(store.done(), crate::viewed::Done(2), "round {round}");
        assert_eq!(on_disk(store.folder()), newer, "round {round}");
    }
}

/// A reading of the wall clock, in milliseconds, for the blink cases.
const T: i64 = 1_765_000_000_000;

fn blinks(seconds: i64, at: i64) -> BlinkEvent {
    BlinkEvent::Blinks { seconds, at }
}

fn blinking(since: i64, seconds: i64) -> BlinkCycle {
    BlinkCycle::Blinking { since, seconds }
}

// The cycle of the blink after each message: a mark that does not blink
// leaves it off; one that begins to blink starts a cycle at the reading,
// with a timer of its period; a blink of the same period goes on from its
// start; one of another period starts again at the reading with the new
// timer; and a mark that stops blinking ends the cycle and its timer.
#[test]
fn each_message_moves_the_blink_cycle_and_its_timer() {
    let off = BlinkCycle::Off.step(BlinkEvent::DoesNotBlink);
    assert_eq!(off, BlinkCycle::Off);
    assert_eq!(off.timer(), None);

    let started = BlinkCycle::Off.step(blinks(2, T));
    assert_eq!(started, blinking(T, 2));
    assert_eq!(started.timer(), Some(2));

    let kept = started.step(blinks(2, T + 30_000));
    assert_eq!(kept, blinking(T, 2));
    assert_eq!(kept.timer(), Some(2));

    let moved = kept.step(blinks(4, T + 31_000));
    assert_eq!(moved, blinking(T + 31_000, 4));
    assert_eq!(moved.timer(), Some(4));

    let ended = moved.step(BlinkEvent::DoesNotBlink);
    assert_eq!(ended, BlinkCycle::Off);
    assert_eq!(ended.timer(), None);
}

// A message while the mark blinks at the same period, later in the cycle,
// keeps the start of the cycle, so the frames keep their period.
#[test]
fn a_blink_of_the_same_period_keeps_its_start() {
    let cycle = blinking(T, 2).step(blinks(2, T + 3_000));
    assert_eq!(cycle, blinking(T, 2));
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T + 3_000),
        Frame::Plain
    );
}

// A mark that begins to blink, with what it blinks left at its default,
// shows the large "!" at once, and for the whole first period of 2 s.
#[test]
fn a_new_blink_starts_with_the_large_exclamation_mark() {
    let cycle = BlinkCycle::Off.step(blinks(2, T));
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T),
        Frame::Large
    );
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T + 1_999),
        Frame::Large
    );
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T + 2_000),
        Frame::Plain
    );
}

// A blink of 2 s that becomes one of 4 s starts again at the reading: the
// large "!" then, the plain frame 4 s later, and only the timer of 4 s.
#[test]
fn a_blink_of_another_period_starts_again_with_its_own_timer() {
    let t = T + 3_000;
    let cycle = blinking(T, 2).step(blinks(4, t));
    assert_eq!(cycle, blinking(t, 4));
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), t),
        Frame::Large
    );
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), t + 3_999),
        Frame::Large
    );
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), t + 4_000),
        Frame::Plain
    );
    assert_eq!(cycle.timer(), Some(4));
}

// A mark that stops blinking ends the cycle and its timer, and a blink
// after it starts again from the large "!", not from the old cycle.
#[test]
fn a_blink_that_stops_ends_its_cycle_and_its_timer() {
    let ended = blinking(T, 2).step(BlinkEvent::DoesNotBlink);
    assert_eq!(ended, BlinkCycle::Off);
    assert_eq!(ended.timer(), None);

    let t = T + 2_500;
    let again = ended.step(blinks(2, t));
    assert_eq!(again, blinking(t, 2));
    assert_eq!(
        again.frame(Some(Frames::Blink), AlertIcon::default(), t),
        Frame::Large
    );
}

// The frame is read from the cycle without changing it: the same cycle,
// frames, choice of what blinks and reading of the clock give the same
// frame each time.
#[test]
fn the_frame_is_read_from_the_cycle_alone() {
    let cycle = blinking(T, 2);
    for millis in [T, T + 1_999, T + 2_000, T + 5_000] {
        let first = cycle.frame(Some(Frames::Blink), AlertIcon::default(), millis);
        assert_eq!(
            cycle.frame(Some(Frames::Blink), AlertIcon::default(), millis),
            first
        );
    }
    assert_eq!(cycle, blinking(T, 2));
}

// The frame for each kind of mark, with what it blinks left at its
// default: none or a plain mark gives the plain frame and a steady one the
// badged frame, whatever the cycle; a blinking mark alternates the large
// "!" with the plain frame from the start of its cycle; and a blinking
// mark with no cycle yet, because it changed after the update read the
// clock, shows the large "!", with no timer until the next message.
#[test]
fn each_kind_of_mark_gives_its_frame() {
    for cycle in [BlinkCycle::Off, blinking(T, 2)] {
        for millis in [T, T + 2_000] {
            let icon = AlertIcon::default();
            assert_eq!(cycle.frame(None, icon, millis), Frame::Plain);
            assert_eq!(cycle.frame(Some(Frames::Plain), icon, millis), Frame::Plain);
            assert_eq!(
                cycle.frame(Some(Frames::Steady), icon, millis),
                Frame::Badged
            );
        }
    }

    let cycle = blinking(T, 2);
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T + 1_000),
        Frame::Large
    );
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T + 3_000),
        Frame::Plain
    );
    assert_eq!(
        cycle.frame(Some(Frames::Blink), AlertIcon::default(), T + 5_000),
        Frame::Large
    );

    for millis in [T, T + 2_000, T + 3_000] {
        assert_eq!(
            BlinkCycle::Off.frame(Some(Frames::Blink), AlertIcon::default(), millis),
            Frame::Large
        );
    }
    assert_eq!(BlinkCycle::Off.timer(), None);
}

// A blink of 2 s whose view reads the clock 1 s and 3 s before the start
// of its cycle, as after the wall clock was set back. No whole period has
// passed, so both readings show the large "!", the first frame of the
// cycle with what it blinks left at its default.
#[test]
fn a_reading_before_the_start_of_the_blink_shows_the_large_exclamation_mark() {
    let cycle = blinking(T, 2);
    for millis in [T - 1_000, T - 3_000] {
        assert_eq!(
            cycle.frame(Some(Frames::Blink), AlertIcon::default(), millis),
            Frame::Large,
            "{} ms before the start",
            T - millis
        );
    }
}

// The frame that the view finds, in each of its four lines, for both
// choices of what a blink shows: the weather icon alone for no mark or
// the mark off, the badged icon for the steady mark, and for a blink
// the choice's frame and then the weather icon, also before the cycle
// has begun and at a reading before its start. The large "!" never
// shows for a steady mark, the mark off or a blink of the badge, and
// the badged icon never blinks with the large "!" chosen.
#[test]
fn the_frame_of_each_line_of_the_view_follows_the_choice_of_the_blink() {
    let since = 1_764_016_609_000;
    let cycle = BlinkCycle::Off.step(BlinkEvent::Blinks {
        seconds: 2,
        at: since,
    });
    for (icon, blinked) in [
        (AlertIcon::Large, Frame::Large),
        (AlertIcon::Badge, Frame::Badged),
    ] {
        for millis in [since, since + 2_000, since + 3_999, since - 3_000] {
            for state in [BlinkCycle::Off, cycle] {
                assert_eq!(state.frame(None, icon, millis), Frame::Plain, "{icon:?}");
                assert_eq!(
                    state.frame(Some(Frames::Plain), icon, millis),
                    Frame::Plain,
                    "{icon:?}"
                );
                assert_eq!(
                    state.frame(Some(Frames::Steady), icon, millis),
                    Frame::Badged,
                    "{icon:?}"
                );
            }
            assert_eq!(
                BlinkCycle::Off.frame(Some(Frames::Blink), icon, millis),
                blinked,
                "{icon:?}"
            );
        }
        assert_eq!(cycle.frame(Some(Frames::Blink), icon, since), blinked);
        assert_eq!(
            cycle.frame(Some(Frames::Blink), icon, since + 1_999),
            blinked
        );
        assert_eq!(
            cycle.frame(Some(Frames::Blink), icon, since + 2_000),
            Frame::Plain
        );
        assert_eq!(
            cycle.frame(Some(Frames::Blink), icon, since + 4_000),
            blinked
        );
        assert_eq!(
            cycle.frame(Some(Frames::Blink), icon, since - 3_000),
            blinked
        );
    }
}
