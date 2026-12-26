//! Tests of the lines that the applet logs about the panel's alert mark
//! when it starts with saved answers and the popup opens by the start
//! option. The headless check reads these lines, since it can see no
//! pixels of the panel.

use super::test_applet::new_applet;
use super::tests::{button, close_surface, set_wall, test_wall};
use super::*;

use crate::disk_cache::DiskCache;
use crate::refresh::tests::denver_settings;
use crate::test_provider::{Almanac, Canned, WARNINGS_URL};
use std::path::Path;
use std::sync::Arc;

/// The place of the saved answers, as the test provider names it.
const PLACE: &str = "39.74,-104.99";

/// The wall clock of every step, well inside the saved alert.
fn now() -> Time {
    super::tests::at("2026-12-04T18:00:00Z")
}

/// Fills `folder` as an earlier run of the applet would: a forecast and
/// one severe alert of the place, saved on disk, with no alert read.
fn save_answers(folder: &Path) {
    let transport = Canned::new();
    transport.set_clock(now());
    transport.answer_forecast(PLACE);
    transport.answer(WARNINGS_URL, PLACE, "storm severe 2099-01-01T00:00:00Z");
    let provider = Arc::new(Almanac::with_warnings(transport));
    let mut refresh = Refresh::new(provider, Some(DiskCache::new(folder.to_owned(), "almanac")));
    refresh.start_viewed(Viewed::default());
    let clocks = Clocks::read();
    let mut job = refresh.settings_changed(denver_settings(), clocks);
    while let Some(next) = job {
        job = refresh.finished(next.run_at(now()), clocks);
    }
    assert!(refresh.alerts().is_some(), "the alert answer was read");
}

/// An applet that starts on `folder` with the start option set to the
/// forecast page, and the read of its saved answers, which it has not yet
/// been handed. A transport with no answers asks the service nothing.
fn starting(folder: &Path) -> (Sundog, Message) {
    let provider = Arc::new(Almanac::with_warnings(Canned::new()));
    let disk = DiskCache::new(folder.to_owned(), "almanac");
    let mut applet = new_applet(Refresh::new(provider, Some(disk)));
    applet.wall = test_wall;
    set_wall(now());
    applet.refresh.start_viewed(Viewed::default());
    applet.popup = Popup::Starting(Some(Page::Forecast));
    let load = applet
        .refresh
        .settings_changed(denver_settings(), Clocks::read())
        .expect("a place reads the disk first");
    let read = Message::Done(Box::new(load.run_at(now())));
    (applet, read)
}

/// Hands `message` to the applet and gives back the lines of the alert
/// mark that it logged.
fn mark_lines(applet: &mut Sundog, message: Message) -> Vec<String> {
    crate::take_logged();
    applet.send(message);
    crate::take_logged()
        .into_iter()
        .filter(|line| line.contains("alert mark"))
        .collect()
}

/// The panel window's first showing, which opens the popup by the start
/// option.
fn panel_shown(applet: &Sundog) -> Message {
    let main = applet.core.main_window_id().unwrap();
    Message::Opened(main, Size::new(40.0, 36.0))
}

// The read of a saved severe alert ends before the panel window shows:
// the line at start logs the mark blinking, and the open of the popup
// that follows, which views the alert, logs the mark again, steady. A
// second open, by a press after the popup has closed, leaves the mark
// as it was and logs no line of it.
#[test]
fn an_open_after_the_read_logs_the_mark_it_makes_steady() {
    let folder = crate::testing::scratch("start-log-read-first");
    save_answers(&folder);
    let (mut applet, read) = starting(&folder);
    assert_eq!(
        mark_lines(&mut applet, read),
        ["at start the panel shows the alert mark: severe, #E5484D, blink"]
    );
    let shown = panel_shown(&applet);
    assert_eq!(
        mark_lines(&mut applet, shown),
        ["the open of the popup changes the alert mark: severe, #E5484D, steady"]
    );
    let open = applet.popup.surface().expect("the start option opened it");
    close_surface(&mut applet, open.id);
    assert!(applet.popup.surface().is_none());
    let lines = mark_lines(&mut applet, Message::Pressed(button()));
    assert!(applet.popup.surface().is_some(), "the press opens it again");
    assert!(lines.is_empty(), "{lines:?}");
}

// The panel window shows and the popup opens before the read of the same
// saved alert ends: the open has nothing to change and logs no mark, and
// the line at start then logs the mark steady, once.
#[test]
fn an_open_before_the_read_logs_no_mark_and_the_start_line_says_steady() {
    let folder = crate::testing::scratch("start-log-open-first");
    save_answers(&folder);
    let (mut applet, read) = starting(&folder);
    let shown = panel_shown(&applet);
    assert!(mark_lines(&mut applet, shown).is_empty());
    assert_eq!(
        mark_lines(&mut applet, read),
        ["at start the panel shows the alert mark: severe, #E5484D, steady"]
    );
}
