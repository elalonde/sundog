//! Tests of the period of the alert mark's blink: the frames that the panel
//! button shows over time for each period, the timer that drives them, and
//! the list `Alert mark on the panel` that chooses the period.

use super::tests::{
    at, denver_applet, drawn_frame, run_task, set_wall, set_wall_millis, settings_files,
};
use super::*;
use crate::config::AlertMark;
use cosmic::Application;
use cosmic::iced::advanced::subscription::{Hasher, into_recipes};
use std::hash::Hasher as _;

/// The identities of the parts of a subscription.
fn identities(subscription: Subscription<Message>) -> Vec<u64> {
    into_recipes(subscription)
        .iter()
        .map(|recipe| {
            let mut hasher = Hasher::default();
            recipe.hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// The periods, in seconds, of the blink timers that the applet runs now.
/// Each period from 1 s to 10 s is looked for, so that a timer of a period
/// outside the setting's range shows too.
fn blink_timers(applet: &Sundog) -> Vec<i64> {
    let running = identities(applet.subscription());
    (1..=10)
        .filter(|&seconds| {
            identities(blink_timer(seconds))
                .iter()
                .all(|identity| running.contains(identity))
        })
        .collect()
}

/// The Denver applet with the Dallas Freeze Warning active and not read
/// from `start` on, with the alert mark `mark` applied as the settings
/// page applies a choice. The key is applied with no popup open, since an
/// open popup counts the alerts as read and stops the blink.
fn blinking_applet(mark: AlertMark, start: Time) -> Sundog {
    blinking_from(mark, start.unix() * 1000)
}

/// The applet of `blinking_applet`, whose blink begins at `millis`
/// milliseconds since the epoch, which may fall inside a second.
fn blinking_from(mark: AlertMark, millis: i64) -> Sundog {
    let (mut applet, _) = denver_applet();
    set_wall_millis(millis);
    let start = Time::from_unix(millis.div_euclid(1000));
    let _ = applet.write_key(KeyWrite::AlertMark(mark));
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", start);
    applet.refresh.hold_alerts(Some(alerts), None);
    applet.send(Message::Blink);
    applet
}

/// The frame that the button shows `second` seconds after `start`, after
/// the tick of the timer that makes a new view.
fn frame_at(applet: &mut Sundog, start: Time, second: i64) -> Frame {
    set_wall(start.plus(second));
    applet.send(Message::Blink);
    drawn_frame(applet)
}

// With an unread alert and no file that chooses what the blink shows,
// each period shows the large "!" for that many seconds from the moment
// the alert comes, then the plain frame for as many, then the large "!"
// again: a blink of 2 s shows the "!" at 0 s and still at 1 s, the plain
// frame at 2 s and the "!" at 4 s; a blink of 5 s the "!" at 0 s, the
// plain frame at 5 s and the "!" at 10 s; a blink of 1 s the plain frame
// at 1 s and the "!" at 2 s. The one timer of the blink has the period of
// the setting.
// This test looks at whole seconds only; the test after it looks at the
// last millisecond before each change.
#[test]
fn each_period_shows_each_frame_for_that_many_seconds() {
    let start = at("2026-11-24T20:36:49Z");
    let cases: [(u8, &[(i64, Frame)]); 3] = [
        (
            2,
            &[
                (0, Frame::Large),
                (1, Frame::Large),
                (2, Frame::Plain),
                (3, Frame::Plain),
                (4, Frame::Large),
            ],
        ),
        (
            5,
            &[
                (0, Frame::Large),
                (4, Frame::Large),
                (5, Frame::Plain),
                (9, Frame::Plain),
                (10, Frame::Large),
            ],
        ),
        (
            1,
            &[(0, Frame::Large), (1, Frame::Plain), (2, Frame::Large)],
        ),
    ];
    for (seconds, frames) in cases {
        let mut applet = blinking_applet(AlertMark::Blink(seconds), start);
        assert_eq!(blink_timers(&applet), [i64::from(seconds)], "{seconds} s");
        for &(second, frame) in frames {
            assert_eq!(
                frame_at(&mut applet, start, second),
                frame,
                "a blink of {seconds} s at {second} s"
            );
        }
    }
}

// A blink that begins inside a second shows each frame for its whole
// period, to the millisecond. A blink of 1 s that begins 990 ms into a
// second still shows the large "!" 999 ms later and the plain frame at
// 1000 ms, then the plain frame at 1999 ms and the "!" again at 2000 ms.
// A blink of 2 s that begins 400 ms into a second shows the "!" until
// 1999 ms and the plain frame from 2000 ms. A frame worked out in whole
// seconds would change at the next whole second, up to a second early, so
// each frame before an edge would already be the next.
#[test]
fn each_frame_changes_at_its_period_from_the_start_and_not_before() {
    let start = at("2026-11-24T20:36:49Z").unix() * 1000;
    let cases: [(u8, i64, i64, Frame); 6] = [
        (1, 990, 999, Frame::Large),
        (1, 990, 1000, Frame::Plain),
        (1, 990, 1999, Frame::Plain),
        (1, 990, 2000, Frame::Large),
        (2, 400, 1999, Frame::Large),
        (2, 400, 2000, Frame::Plain),
    ];
    for (seconds, offset, after, frame) in cases {
        let began = start + offset;
        let mut applet = blinking_from(AlertMark::Blink(seconds), began);
        set_wall_millis(began + after);
        applet.send(Message::Blink);
        assert_eq!(
            drawn_frame(&applet),
            frame,
            "a blink of {seconds} s from {offset} ms, {after} ms later"
        );
    }
}

// Each period from 1 s to 5 s runs one blink timer of that period while an
// alert is unread. With the steady badge or no mark there is no blink
// timer, and once the alert is read the badge stays with no timer either,
// so that the applet is not woken with nothing to blink.
#[test]
fn the_timer_runs_at_the_period_and_only_while_the_mark_blinks() {
    let start = at("2026-11-24T20:36:49Z");
    for seconds in AlertMark::BLINK_PERIODS {
        let applet = blinking_applet(AlertMark::Blink(seconds), start);
        assert_eq!(blink_timers(&applet), [i64::from(seconds)], "{seconds} s");
    }
    for mark in [AlertMark::Steady, AlertMark::Off] {
        let mut applet = blinking_applet(mark, start);
        assert_eq!(blink_timers(&applet), Vec::<i64>::new(), "{mark:?}");
        let expected = if mark == AlertMark::Steady {
            Frame::Badged
        } else {
            Frame::Plain
        };
        for second in [0, 1, 2, 5] {
            assert_eq!(frame_at(&mut applet, start, second), expected, "{mark:?}");
        }
    }

    let mut applet = blinking_applet(AlertMark::Blink(3), start);
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", start);
    applet.send(Message::StatementOpened(alerts.alerts[0].id.clone()));
    assert_eq!(blink_timers(&applet), Vec::<i64>::new());
    assert_eq!(frame_at(&mut applet, start, 3), Frame::Badged);
}

// A blink of 2 s shows the plain frame at 3 s. Choosing a blink of 4 s
// then starts the cycle again: the large "!" at once, still at 6 s, where
// the old cycle would show the plain frame, and the plain frame 4 s after
// the choice, with one timer, of 4 s.
#[test]
fn a_new_period_starts_the_blink_again_from_the_large_exclamation_mark() {
    let start = at("2026-11-24T20:36:49Z");
    let mut applet = blinking_applet(AlertMark::Blink(2), start);
    assert_eq!(frame_at(&mut applet, start, 3), Frame::Plain);

    set_wall(start.plus(3));
    let _ = applet.write_key(KeyWrite::AlertMark(AlertMark::Blink(4)));
    // The blink follows the settings in the pass after each message.
    applet.send(Message::Blink);
    assert_eq!(drawn_frame(&applet), Frame::Large);
    assert_eq!(blink_timers(&applet), [4]);
    assert_eq!(frame_at(&mut applet, start, 6), Frame::Large);
    assert_eq!(frame_at(&mut applet, start, 7), Frame::Plain);
    assert_eq!(frame_at(&mut applet, start, 11), Frame::Large);
}

// A blink of 2 s of the large "!" shows the plain frame at 3 s. A new
// file that chooses the badge, applied with no restart while the mark
// blinks, keeps the cycle where it is: still the plain frame at 3 s, the
// badged icon at 4 s and 5 s and the plain frame at 6 s, with the one
// timer of 2 s. Choosing the large "!" again at 7 s keeps the cycle too:
// the plain frame at 7 s and the "!" at 8 s. A cycle started again at a
// change would show the new frame at the moment of the change.
#[test]
fn a_change_of_what_the_blink_shows_keeps_the_cycle() {
    let start = at("2026-11-24T20:36:49Z");
    let mut applet = blinking_applet(AlertMark::Blink(2), start);
    assert_eq!(frame_at(&mut applet, start, 3), Frame::Plain);
    for (second, icon, frames) in [
        (
            3,
            AlertIcon::Badge,
            [
                (3, Frame::Plain),
                (4, Frame::Badged),
                (5, Frame::Badged),
                (6, Frame::Plain),
            ],
        ),
        (
            7,
            AlertIcon::Large,
            [
                (7, Frame::Plain),
                (8, Frame::Large),
                (9, Frame::Large),
                (10, Frame::Plain),
            ],
        ),
    ] {
        set_wall(start.plus(second));
        let settings = Settings {
            alert_icon: icon,
            ..applet.settings_in_force().clone()
        };
        super::tests::watched(&mut applet, settings);
        assert_eq!(applet.settings_in_force().alert_icon, icon);
        assert_eq!(
            applet.mark_frames(start.plus(second)),
            Some(view::Frames::Blink)
        );
        for (at_second, frame) in frames {
            assert_eq!(
                frame_at(&mut applet, start, at_second),
                frame,
                "{icon:?} at {at_second} s"
            );
        }
        assert_eq!(blink_timers(&applet), [2], "{icon:?}");
    }
}

// The list `Alert mark on the panel` has its seven entries in order. It
// shows `Blink every 2 s` with no file, for `Blink(2)` and for the
// `SlowBlink` of the older version, and `Steady (no blink)` for
// `Blink(0)`. Each entry, chosen on the settings page, writes the name of
// its value to the key file and shows as chosen. Once the popup has closed
// and an update of the alert has come, not read, the mark has the frames
// of the table of marks: a blink at the period of the entry from the
// moment the update came, the steady badge, or the plain icon.
#[test]
fn each_entry_of_the_alert_mark_list_writes_its_value_and_blinks_at_its_period() {
    crate::i18n::testing::english();
    let start = at("2026-11-24T20:36:49Z");
    let mut applet = blinking_applet(AlertMark::default(), start);
    // The list takes a choice only while a place of My places has alerts,
    // so Denver is known to be inside the area of the US service.
    let mut inside = applet.settings_in_force().clone();
    inside.places = crate::places::my_places(&inside);
    inside.places[0].area = crate::provider::Area::Inside;
    let _ = applet.apply_settings(inside);
    applet.send(Message::Pressed(super::tests::button()));
    applet.send(Message::Show(Page::Settings));
    let files = settings_files(&applet);
    std::fs::create_dir_all(&files).unwrap();

    let shown_for = |applet: &mut Sundog, file: Option<&str>| {
        let key = files.join("alert_mark");
        match file {
            Some(text) => std::fs::write(&key, text).unwrap(),
            None => {
                let _ = std::fs::remove_file(&key);
            }
        }
        let (settings, _) = Settings::read(&files);
        let watched = Settings {
            alert_mark: settings.alert_mark,
            ..applet.settings_in_force().clone()
        };
        super::tests::watched(applet, watched);
        let choice = applet.settings_view().alert_mark;
        choice.entries[choice.shown].clone()
    };
    assert_eq!(shown_for(&mut applet, None), "Blink every 2 s");
    assert_eq!(shown_for(&mut applet, Some("Blink(2)")), "Blink every 2 s");
    assert_eq!(shown_for(&mut applet, Some("SlowBlink")), "Blink every 2 s");
    assert_eq!(
        shown_for(&mut applet, Some("Blink(0)")),
        "Steady (no blink)"
    );

    let table = [
        ("Blink every 1 s", "Blink(1)", "blink"),
        ("Blink every 2 s", "Blink(2)", "blink"),
        ("Blink every 3 s", "Blink(3)", "blink"),
        ("Blink every 4 s", "Blink(4)", "blink"),
        ("Blink every 5 s", "Blink(5)", "blink"),
        ("Steady (no blink)", "Steady", "steady"),
        ("Off", "Off", "plain"),
    ];
    let entries = applet.settings_view().alert_mark.entries;
    assert_eq!(
        entries,
        table.iter().map(|(entry, _, _)| *entry).collect::<Vec<_>>()
    );

    for (index, (entry, text, frames)) in table.into_iter().enumerate() {
        let chosen_at = start.plus(100 * (index as i64 + 1));
        set_wall(chosen_at);
        if applet.popup.opening().is_none() {
            applet.send(Message::Pressed(super::tests::button()));
            applet.send(Message::Show(Page::Settings));
        }
        let value = page::ALERT_MARKS[index];
        run_task(applet.update(Message::AlertMark(value)));
        let written = std::fs::read_to_string(files.join("alert_mark")).unwrap();
        assert_eq!(written, text, "{entry}");
        let choice = applet.settings_view().alert_mark;
        assert_eq!(choice.entries[choice.shown], entry);
        // The open popup read the alert it held. An update of the alert
        // that comes after the popup closed is not read, so the mark shows
        // the chosen frames from that moment.
        applet.send(Message::Pressed(super::tests::button()));
        let mut updated =
            crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", chosen_at);
        updated.alerts[0].id = format!("{}.{index}", updated.alerts[0].id);
        applet.refresh.hold_alerts(Some(updated), None);
        applet.send(Message::Blink);
        let shown = applet.mark_frames(chosen_at).expect("an alert is active");
        assert_eq!(shown.name(), frames, "{entry}");

        let period = value.blink_seconds();
        assert_eq!(
            blink_timers(&applet),
            period.into_iter().collect::<Vec<_>>(),
            "{entry}"
        );
        if let Some(seconds) = period {
            let since = chosen_at.unix() - start.unix();
            assert_eq!(frame_at(&mut applet, start, since), Frame::Large);
            assert_eq!(
                frame_at(&mut applet, start, since + seconds - 1),
                Frame::Large,
                "{entry}"
            );
            assert_eq!(
                frame_at(&mut applet, start, since + seconds),
                Frame::Plain,
                "{entry}"
            );
        }
    }
}
