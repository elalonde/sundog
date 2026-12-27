use super::*;

use super::test_applet::new_applet;
use crate::panel::PanelSize;
use crate::popup::PressedDay;
use crate::refresh::tests::Counting;
use crate::test_inputs::{new_cards, page_inputs};
use crate::test_provider::{Almanac, Gate, Silent};
use cosmic::Application;
use cosmic::cctk::sctk::reexports::protocols::xdg::shell::client::xdg_positioner::{
    Anchor as EdgeAnchor, Gravity,
};
use std::collections::BTreeSet;
use std::sync::Arc;

// The panel button uses libcosmic's style for applet buttons.
#[test]
fn panel_button_has_the_applet_class() {
    assert!(matches!(button_class(), theme::Button::AppletIcon));
}

/// The message that the applet's event subscription makes of a bound
/// that the panel sends in a Wayland configure.
fn bound_message(bound: Option<Size>) -> Option<Message> {
    let event = Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Window(
        wayland::WindowEvent::SuggestedBounds(bound),
    )));
    window_events(event, event::Status::Ignored, window::Id::RESERVED)
}

// The panel's bound goes from the Wayland event through `update` to the
// limits of the window's sizing widget, on each axis on its own: on a
// top panel (0, 30) caps the height and (40, 30) also the width along
// the panel; on a left panel (30, 0) caps the width and (30, 40) also
// the height. A bound of (0, 0), or the panel taking its bound back,
// caps nothing, and other window events make no message.
#[test]
fn panel_bound_from_the_wayland_event_caps_the_window() {
    let free = f32::INFINITY;
    let cases = [
        (
            Anchor::Top,
            Some(Size::new(0.0, 30.0)),
            Size::new(free, 30.0),
        ),
        (
            Anchor::Top,
            Some(Size::new(40.0, 30.0)),
            Size::new(40.0, 30.0),
        ),
        (
            Anchor::Left,
            Some(Size::new(30.0, 0.0)),
            Size::new(30.0, free),
        ),
        (
            Anchor::Left,
            Some(Size::new(30.0, 40.0)),
            Size::new(30.0, 40.0),
        ),
        (
            Anchor::Top,
            Some(Size::new(0.0, 0.0)),
            Size::new(free, free),
        ),
    ];
    for (anchor, bound, expected) in cases {
        let panel = PanelInputs {
            anchor,
            ..PanelInputs::default()
        };
        let provider = Arc::new(Almanac::new(Arc::new(Silent)));
        let (mut applet, _) = Sundog::new(Core::default(), panel, Refresh::new(provider, None));
        assert_eq!(applet.window_limits().max(), Size::new(free, free));
        let message = bound_message(bound).expect("the bound makes a message");
        applet.send(message);
        assert_eq!(
            applet.window_limits().max(),
            expected,
            "{anchor:?} {bound:?}"
        );
        applet.send(bound_message(None).unwrap());
        assert_eq!(applet.window_limits().max(), Size::new(free, free));
    }
    let focus = Event::Window(window::Event::Focused);
    assert!(window_events(focus, event::Status::Ignored, window::Id::RESERVED).is_none());
}

// With a transport that holds every request until the test lets it
// go, a round is started and then the clocks tick, the wake-up comes,
// the unit changes and the panel is drawn: each update and each view
// ends while the transport still holds, and asks it nothing, since the
// round runs on a thread of its own and the messages change memory
// only. An update or a view that ran the round itself could not end,
// and the transport tells the test of its request at once. The applet
// runs on a thread of its own, so that a step that waits on anything
// else fails the test after 30 s instead of hanging it. No step is
// timed, so that a slow host fails nothing.
#[test]
fn update_and_view_return_at_once_while_a_request_hangs() {
    enum Seen {
        Asked(String),
        Ended,
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    let told = sender.clone();
    let gate = Gate::new(move |url| {
        let _ = told.send(Seen::Asked(url.to_owned()));
    });
    let transport = Arc::new(gate.clone());
    std::thread::spawn(move || {
        let provider = Arc::new(Almanac::new(transport));
        let refresh = Refresh::new(provider, None);
        let (mut applet, _) = Sundog::new(Core::default(), PanelInputs::default(), refresh);
        let place = crate::refresh::tests::denver_settings();
        let load = applet
            .refresh
            .settings_changed(place.clone(), Clocks::read())
            .unwrap();
        let done = load.run();
        let celsius = Settings {
            unit: UnitSetting::Celsius,
            ..place
        };
        let messages = [
            Message::Done(Box::new(done)),
            Message::Tick,
            Message::Wake(1),
            Message::StartFailed(celsius),
            Message::Pressed(button()),
        ];
        for message in messages {
            applet.send(message);
            let _ = applet.view();
        }
        let _ = sender.send(Seen::Ended);
    });
    let seen = receiver.recv_timeout(Duration::from_secs(30));
    gate.open();
    match seen.expect("an update or a view never ended") {
        Seen::Asked(url) => panic!("an update or a view waited on a request for {url}"),
        Seen::Ended => {}
    }
}

/// The button's rectangle in the window, as a press reports it.
pub(super) fn button() -> Rectangle {
    Rectangle::new(cosmic::iced::Point::new(2.0, 0.0), Size::new(60.0, 36.0))
}

/// An applet on `anchor` with the Denver place and a transport that
/// never answers, whose first rounds were lost: no job runs and the
/// next round waits for its backoff. Any round that an action starts
/// then shows as a running job.
fn idle_applet(anchor: Anchor) -> Sundog {
    idle_applet_over(anchor, Arc::new(Silent))
}

/// The applet of `idle_applet`, whose rounds would ask `transport`.
fn idle_applet_over(anchor: Anchor, transport: Arc<dyn crate::http::Transport>) -> Sundog {
    let provider = Arc::new(Almanac::new(transport));
    let mut core = Core::default();
    core.set_main_window_id(Some(window::Id::unique()));
    let panel = PanelInputs {
        anchor,
        ..PanelInputs::default()
    };
    let (mut applet, _) = Sundog::new(core, panel, Refresh::new(provider, None));
    let place = crate::refresh::tests::denver_settings();
    applet.send(Message::StartFailed(place));
    for _ in 0..3 {
        if applet.refresh.idle() {
            break;
        }
        let job = applet.refresh.running_job().unwrap();
        applet.send(Message::Lost(job));
    }
    assert!(applet.refresh.idle());
    applet
}

// With the start option set to each of the three pages, the panel
// window's first showing opens the popup on that page, and the
// popup's own first showing logs one line with the page's name, which
// is all that the headless sway check can see of the popup.
#[test]
fn the_start_option_opens_its_page_and_logs_it_once_shown() {
    crate::i18n::testing::english();
    for (page, line) in [
        (Page::Forecast, "popup shown: forecast"),
        (Page::Settings, "popup shown: settings"),
        (Page::About, "popup shown: about"),
    ] {
        let mut started = idle_applet(Anchor::Top);
        started.popup = Popup::Starting(Some(page));
        let main = started.core.main_window_id().unwrap();
        let _ = started.update(Message::Opened(main, Size::new(40.0, 36.0)));
        let open = started
            .popup
            .surface()
            .expect("the start option opens the popup");
        assert_eq!(open.page, page);
        let _ = crate::take_logged();
        let _ = started.update(Message::Opened(open.id, Size::new(480.0, 400.0)));
        assert_eq!(crate::take_logged(), [line]);
    }
}

/// Ends the surface `id` as the compositor does after a click outside
/// the popup. The applet learns of it only when libcosmic asks it for
/// the message of a closing surface, so the tests go the same way
/// rather than sending the message themselves.
pub(super) fn close_surface(applet: &mut Sundog, id: window::Id) {
    if let Some(message) = applet.on_close_requested(id) {
        applet.send(message);
    }
}

/// Presses a key in the window `id` the way the event loop does: the
/// keyboard event goes through the applet's event filter, and the
/// message it makes, if any, goes to `update`. A filter that drops the
/// key then shows as a popup that stays open.
fn key_press(applet: &mut Sundog, key: Named, id: window::Id) {
    let event = Event::Keyboard(keyboard::Event::KeyPressed {
        key: keyboard::Key::Named(key),
        modified_key: keyboard::Key::Named(key),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::default(),
        text: None,
        repeat: false,
    });
    if let Some(message) = window_events(event, event::Status::Ignored, id) {
        applet.send(message);
    }
}

thread_local! {
    /// The addresses that the test openers of this thread were asked
    /// to open, in order.
    pub(super) static OPENED: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The opener of every test applet: it opens nothing, keeps the
/// address, and fails as a system with no portal would.
pub(super) fn refusing_opener(address: String) -> links::Opening {
    OPENED.with(|opened| opened.borrow_mut().push(address));
    Box::pin(async { Err("no portal in the tests".to_owned()) })
}

/// An opener that keeps the address and says it was handed on.
pub(super) fn accepting_opener(address: String) -> links::Opening {
    OPENED.with(|opened| opened.borrow_mut().push(address));
    Box::pin(async { Ok(()) })
}

/// A config root of its own for each test applet.
pub(super) fn scratch_folder() -> Folder {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Folder::Root(crate::testing::scratch(&format!("applet-config-{n}")))
}

/// The folder of the key files that the applet writes, under its
/// config root.
pub(super) fn settings_files(applet: &Sundog) -> std::path::PathBuf {
    let Folder::Root(root) = &applet.config_folder else {
        panic!("a test applet writes to the account's settings");
    };
    root.join("cosmic").join(APP_ID).join("v1")
}

/// Deletes the key files in `folder`, which does not exist before the
/// first write, so that the files there afterwards are the keys written
/// since, even a key written with the value it already had.
#[track_caller]
pub(super) fn delete_key_files(folder: &std::path::Path) {
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries {
            std::fs::remove_file(entry.unwrap().path()).unwrap();
        }
    }
}

/// Runs `task`, as the toolkit would after an update, to its end, and
/// gives each message it sends with the time since the start at which
/// it came. The clock is paused: it jumps to the end of a sleep once
/// nothing else can run, so that a wait of minutes costs no time and
/// the times given are exact.
pub(super) fn run_task(task: Task<Message>) -> Vec<(Duration, Message)> {
    use cosmic::iced::futures::StreamExt;

    let Some(stream) = cosmic::iced::runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    runtime.block_on(async move {
        let start = tokio::time::Instant::now();
        stream
            .filter_map(|action| async move {
                match action {
                    cosmic::iced::runtime::Action::Output(cosmic::Action::App(message)) => {
                        Some((start.elapsed(), message))
                    }
                    _ => None,
                }
            })
            .collect()
            .await
    })
}

// A press opens the popup on the forecast page with the grab, and a
// second press closes it. The compositor's close and the Escape key in
// the popup, sent as a keyboard event through the event filter, close
// it; another key, Escape elsewhere and a late close of an earlier
// popup do not. A popup closed on the settings page opens again on the
// forecast page, and none of this starts a round.
#[test]
fn a_press_toggles_the_popup_and_each_close_leaves_it_closed() {
    let mut applet = idle_applet(Anchor::Top);
    let due = applet.refresh.due(Clocks::read());
    let press = |applet: &mut Sundog| {
        applet.send(Message::Pressed(button()));
        applet.popup.surface()
    };

    let first = press(&mut applet).expect("a press opens the popup");
    assert_eq!(first.page, Page::Forecast);
    assert!(first.grab);
    assert_eq!(press(&mut applet), None);

    let second = press(&mut applet).unwrap();
    assert_ne!(second.id, first.id);
    close_surface(&mut applet, first.id);
    assert_eq!(applet.popup.surface(), Some(second));
    close_surface(&mut applet, second.id);
    assert_eq!(applet.popup.surface(), None);

    let third = press(&mut applet).unwrap();
    let main = applet.core.main_window_id().unwrap();
    key_press(&mut applet, Named::Tab, third.id);
    assert_eq!(applet.popup.surface(), Some(third));
    key_press(&mut applet, Named::Escape, main);
    assert_eq!(applet.popup.surface(), Some(third));
    key_press(&mut applet, Named::Escape, third.id);
    assert_eq!(applet.popup.surface(), None);

    press(&mut applet).unwrap();
    applet.send(Message::Show(Page::Settings));
    assert_eq!(applet.popup.surface().unwrap().page, Page::Settings);
    assert_eq!(press(&mut applet), None);
    assert_eq!(press(&mut applet).unwrap().page, Page::Forecast);
    applet.send(Message::Show(Page::Settings));
    let fourth = applet.popup.surface().unwrap();
    close_surface(&mut applet, fourth.id);
    assert_eq!(press(&mut applet).unwrap().page, Page::Forecast);
    applet.send(Message::Show(Page::Forecast));
    assert_eq!(applet.popup.surface().unwrap().page, Page::Forecast);

    assert!(applet.refresh.idle(), "a popup action started a round");
    assert_eq!(applet.refresh.due(Clocks::read()), due);
}

// The menu holds `Settings` and then `About Sundog`, and each shows
// its page. A popup closed on the About page, by a press or by the
// compositor, or on the settings page, opens again on the forecast
// page with no day pressed, also when a day was pressed before.
#[test]
fn each_menu_entry_shows_its_page_and_each_opening_starts_on_the_forecast() {
    crate::i18n::testing::english();
    let labels: Vec<String> = popup::MENU
        .iter()
        .map(|(_, page)| popup::menu_label(*page))
        .collect();
    assert_eq!(labels, ["Settings", "About Sundog"]);
    let mut applet = idle_applet(Anchor::Top);
    let press = |applet: &mut Sundog| {
        applet.send(Message::Pressed(button()));
        applet.popup.surface()
    };
    press(&mut applet).unwrap();
    for (_, page) in popup::MENU {
        applet.send(Message::Show(page));
        assert_eq!(applet.popup.surface().unwrap().page, page, "{page:?}");
        applet.send(Message::Show(Page::Forecast));
    }
    applet.send(Message::Show(Page::About));
    applet.popup.opening_mut().unwrap().selection.day = PressedDay::Day(crate::time::Date {
        year: 2026,
        month: 11,
        day: 24,
    });
    assert_eq!(press(&mut applet), None);
    assert_eq!(press(&mut applet).unwrap().page, Page::Forecast);
    assert_eq!(
        applet.popup.opening().unwrap().selection.day,
        PressedDay::NoDay
    );
    assert_eq!(applet.forecast_view().pressed, None);
    for other in [Page::About, Page::Settings] {
        applet.send(Message::Show(other));
        let open = applet.popup.surface().unwrap();
        close_surface(&mut applet, open.id);
        assert_eq!(
            press(&mut applet).unwrap().page,
            Page::Forecast,
            "{other:?}"
        );
    }
}

// With a transport that holds every request until the test lets it
// go, opening the popup, drawing it, showing the settings page,
// drawing that and closing the popup all end while the transport
// still holds, ask it nothing and start no round. A step that waited
// for an answer could not end, and the transport tells the test of
// the request at once. The applet runs on a thread of its own, so
// that a step that waits on anything else, such as a lock or a file,
// fails the test after 30 s instead of hanging it. No step is timed,
// so that a slow host fails nothing.
#[test]
fn opening_the_popup_and_its_settings_never_waits() {
    enum Seen {
        Asked(String),
        Ended { idle: bool },
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    let told = sender.clone();
    let gate = Gate::new(move |url| {
        let _ = told.send(Seen::Asked(url.to_owned()));
    });
    let transport = Arc::new(gate.clone());
    std::thread::spawn(move || {
        let mut applet = idle_applet_over(Anchor::Top, transport);
        let step = |applet: &mut Sundog, message: Message| {
            applet.send(message);
            if let Some(open) = applet.popup.surface() {
                let _ = applet.view_window(open.id);
            }
            let _ = applet.view();
        };
        step(&mut applet, Message::Pressed(button()));
        step(&mut applet, Message::Show(Page::Settings));
        step(&mut applet, Message::Show(Page::Forecast));
        step(&mut applet, Message::Pressed(button()));
        let idle = applet.refresh.idle();
        let _ = sender.send(Seen::Ended { idle });
    });
    let seen = receiver.recv_timeout(Duration::from_secs(30));
    gate.open();
    match seen.expect("a step of the popup never ended") {
        Seen::Asked(url) => panic!("the popup waited on a request for {url}"),
        Seen::Ended { idle } => assert!(idle, "opening the popup started a round"),
    }
}

thread_local! {
    /// The wall clock of `test_wall` and `test_wall_millis`, in
    /// milliseconds since the epoch. Each test thread has its own, so
    /// tests that move it do not meet.
    static WALL: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

pub(super) fn test_wall() -> Time {
    Time::from_unix(test_wall_millis().div_euclid(1000))
}

pub(super) fn test_wall_millis() -> i64 {
    WALL.with(std::cell::Cell::get)
}

pub(super) fn set_wall(time: Time) {
    set_wall_millis(time.unix() * 1000);
}

pub(super) fn set_wall_millis(millis: i64) {
    WALL.with(|wall| wall.set(millis));
}

/// The forecast page of the open popup, as it would be drawn now.
pub(super) fn page_of(applet: &Sundog) -> ForecastView {
    applet
        .popup
        .opening()
        .and_then(|open| open.forecast.clone())
        .expect("the open popup has a forecast page")
}

// The popup opens while the first round of the Denver place runs, and
// stays open throughout. The end of that round shows its forecast with
// no day pressed, whose strip of the hours has the hour under way as
// `Now`. The tick 30 s after the end of that hour drops its column: the
// next hour becomes `Now` and every later column moves up one. Then the
// third day of the row is pressed. A change of the unit to Celsius
// rewrites the texts, and the next round's new forecast, of other
// weather, replaces the page. Each change shows in the same popup,
// never by a reopening, and the day stays pressed through both; a
// reopening computes the page afresh, with no day pressed.
#[test]
fn the_open_popup_follows_the_clock_the_forecast_and_the_unit() {
    crate::i18n::testing::english();
    let model = crate::provider::sample_model();
    let first = model.hourly.entries[0].clone();
    assert!(first.start <= model.now && model.now < first.end);
    let other = crate::provider::Forecast {
        nearby: model.nearby.clone(),
        time_zone: model.time_zone.clone(),
        ..crate::provider::second_sample_model()
    };
    let provider = Counting::in_turn(vec![Ok(model.clone()), Ok(other)]);
    let mut applet = new_applet(Refresh::new(provider, None));
    // The read alerts start as the read at start of an empty store
    // leaves them, so that a change is written.
    applet.refresh.start_viewed(Viewed::default());
    applet.wall = test_wall;
    set_wall(model.now);

    // The start-up read of the disk finds nothing, so the first round
    // starts; the test holds it while the popup opens.
    let place = crate::refresh::tests::denver_settings();
    let round = applet.first_round(place.clone(), Clocks::read(), model.now);
    applet.send(Message::Pressed(button()));
    let open = applet.popup.surface().expect("a press opens the popup");
    let waiting = page_of(&applet);
    assert_eq!(waiting.message.as_deref(), Some(view::WAITING));
    assert!(waiting.hourly.is_empty());

    // The round ends: its forecast shows in the open popup.
    applet.send(Message::Done(Box::new(round.run_at(model.now))));
    let before = page_of(&applet);
    assert_eq!(before.message, None);
    assert_eq!(before.pressed, None);
    assert_eq!(before.hourly.len(), 24);
    assert_eq!(before.hourly[0].time, popup::NOW);
    assert_eq!(before.daily.len(), 5);

    // The tick past the end of the first hour.
    set_wall(first.end.plus(30));
    applet.send(Message::Tick);
    let after = page_of(&applet);
    assert_eq!(after.pressed, None);
    assert_eq!(after.hourly.len(), 24);
    assert_eq!(after.hourly[0].time, popup::NOW);
    let moved = |column: &popup::HourView| popup::HourView {
        time: String::new(),
        ..column.clone()
    };
    assert_eq!(moved(&after.hourly[0]), moved(&before.hourly[1]));
    assert_eq!(after.hourly[1..23], before.hourly[2..24]);
    let age = |page: &ForecastView| page.current.as_ref().unwrap().tiles[5].value.clone();
    assert_ne!(age(&after), age(&before));

    // The third day of the row is pressed.
    let third = after.daily[2].date;
    applet.send(Message::DayPressed(third));
    let pressed = page_of(&applet);
    assert_eq!(pressed.pressed, Some(third));
    assert!(pressed.hours_back);

    // A change of the unit, which starts no round.
    let celsius = Settings {
        unit: UnitSetting::Celsius,
        ..place
    };
    applet.send(Message::StartFailed(celsius));
    let in_celsius = page_of(&applet);
    assert_eq!(in_celsius.pressed, Some(third), "the unit let the day go");
    assert_eq!(in_celsius.hours_title, pressed.hours_title);
    let temperature = |page: &ForecastView| page.current.as_ref().unwrap().temperature.clone();
    assert!(temperature(&in_celsius).ends_with("°C"));
    assert!(temperature(&after).ends_with("°F"));
    assert_ne!(
        in_celsius.hourly[0].temperature,
        pressed.hourly[0].temperature
    );
    assert_eq!(in_celsius.hourly[0].time, pressed.hourly[0].time);
    assert_ne!(in_celsius.daily[0].high, after.daily[0].high);
    assert_eq!(applet.popup.surface(), Some(open), "the popup was reopened");

    // The next round, an hour later by the clocks of the schedule,
    // brings a forecast of other weather.
    let read = Clocks::read();
    let hour = Duration::from_secs(3600);
    let due = Clocks {
        boot: read.boot + hour,
        monotonic: read.monotonic + hour,
    };
    let next = applet
        .refresh
        .poll(due)
        .expect("a round is due an hour later");
    applet.send(Message::Done(Box::new(next.run_at(first.end.plus(30)))));
    let renewed = page_of(&applet);
    assert_ne!(renewed.current, in_celsius.current);
    assert_ne!(renewed.hourly, in_celsius.hourly);
    assert_eq!(
        renewed.pressed,
        Some(third),
        "a new forecast let the day go"
    );
    assert_eq!(applet.popup.surface(), Some(open), "the popup was reopened");

    // Closed, the popup keeps no page; opened again a day later, its
    // page is computed at that time, with no day pressed.
    applet.send(Message::Pressed(button()));
    assert_eq!(applet.popup, Popup::Closed);
    set_wall(first.end.plus(86_400));
    applet.send(Message::Pressed(button()));
    let reopened = page_of(&applet);
    assert_eq!(reopened.pressed, None);
    assert_ne!(reopened.hourly.first(), renewed.hourly.first());
}

// On a top panel the popup opens under the button and on a left panel
// to its right, 4 px off it, against the rectangle that the press gave,
// with the grab; opened by the start option once the panel window is
// shown, it takes no grab and is placed against the whole window. It is
// at least 480 px wide, with no most width, since a wider font widens
// it, and at most 816 px tall, and the compositor's close of its
// surface leaves it closed.
#[test]
fn the_popup_opens_away_from_the_panel_with_the_right_size() {
    let cases = [
        (Anchor::Top, EdgeAnchor::Bottom, Gravity::Bottom, (0, 4)),
        (Anchor::Left, EdgeAnchor::Right, Gravity::Right, (4, 0)),
    ];
    for (anchor, edge, gravity, offset) in cases {
        let mut applet = idle_applet(anchor);
        applet.send(Message::Pressed(button()));
        let open = applet.popup.surface().unwrap();
        let settings = applet.popup_settings().unwrap();
        assert_eq!(settings.id, open.id);
        assert_eq!(settings.parent, applet.core.main_window_id().unwrap());
        assert!(settings.grab);
        let positioner = &settings.positioner;
        assert_eq!(positioner.anchor, edge, "{anchor:?}");
        assert_eq!(positioner.gravity, gravity, "{anchor:?}");
        assert_eq!(positioner.offset, offset, "{anchor:?}");
        assert_eq!(positioner.constraint_adjustment, 15);
        let anchor_rect = positioner.anchor_rect;
        assert_eq!(
            (
                anchor_rect.x,
                anchor_rect.y,
                anchor_rect.width,
                anchor_rect.height
            ),
            (2, 0, 60, 36)
        );
        assert_eq!(positioner.size_limits.min().width, 480.0);
        assert_eq!(positioner.size_limits.max().width, f32::INFINITY);
        assert_eq!(positioner.size_limits.max().height, 816.0);
        close_surface(&mut applet, open.id);
        assert_eq!(applet.popup.surface(), None);

        let mut started = idle_applet(anchor);
        started.popup = Popup::Starting(Some(Page::Settings));
        let main = started.core.main_window_id().unwrap();
        let _ = started.update(Message::Opened(main, Size::new(40.0, 36.0)));
        let open = started
            .popup
            .surface()
            .expect("the start option opens the popup");
        assert_eq!(open.page, Page::Settings);
        assert!(!open.grab);
        let settings = started.popup_settings().unwrap();
        assert!(!settings.grab);
        let anchor_rect = settings.positioner.anchor_rect;
        assert_eq!(
            (
                anchor_rect.x,
                anchor_rect.y,
                anchor_rect.width,
                anchor_rect.height
            ),
            (0, 0, 40, 36)
        );
        // The option opens the popup once only, not at each showing.
        close_surface(&mut started, open.id);
        let _ = started.update(Message::Opened(main, Size::new(40.0, 36.0)));
        assert_eq!(started.popup, Popup::Closed);
    }
}

/// Lays out `page` in the popup's frame and size limits, with the
/// renderer that the applet draws with, and gives the frame's layout
/// and the bottom edge of the page's bottom row within it.
pub(super) fn popup_layout(page: Element<'_, Message>) -> (Size, Rectangle) {
    popup_layout_under(
        page,
        applet_window::POPUP_WIDTH,
        applet_window::popup_cap(None),
    )
}

/// Lays out `page` as [`popup_layout`] does, in a popup `width` wide
/// whose most height is `cap`.
pub(super) fn popup_layout_under(
    page: Element<'_, Message>,
    width: f32,
    cap: f32,
) -> (Size, Rectangle) {
    use cosmic::iced::core::widget::Tree;

    let mut frame: Element<'_, Message> = widget::container(page)
        .padding(POPUP_PADDING)
        .width(Length::Fixed(width))
        .into();
    let mut tree = Tree::new(frame.as_widget());
    let renderer = forecast::measuring_renderer();
    let limits = applet_window::forecast_popup_limits_under(cap);
    let node = frame.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let page = &node.children()[0];
    let bottom = page.children().last().unwrap().bounds();
    let origin = page.bounds().position();
    let bottom = Rectangle {
        x: origin.x + bottom.x,
        y: origin.y + bottom.y,
        ..bottom
    };
    (node.size(), bottom)
}

/// The width inside the popup's padding, which the pages are laid out
/// in.
pub(super) const CONTENT_WIDTH: f32 = applet_window::POPUP_WIDTH - 2.0 * POPUP_PADDING;

/// The width of the content of a page's body while it scrolls: the
/// width inside the padding less libcosmic's bar, 8 px wide, and the
/// gap before it.
pub(super) const SCROLLING_WIDTH: f32 = CONTENT_WIDTH - 8.0 - forecast::SCROLLBAR_GAP;

/// Lays out the page `page` as the popup's frame lays it out when the
/// popup's most height is `cap`: at most `width` wide, inside the
/// frame's padding.
pub(super) fn layout_under(
    page: Element<'_, Message>,
    width: f32,
    cap: f32,
) -> cosmic::iced::core::layout::Node {
    use cosmic::iced::core::widget::Tree;

    let mut page = page;
    let mut tree = Tree::new(page.as_widget());
    let renderer = forecast::measuring_renderer();
    let limits = Limits::new(Size::ZERO, Size::new(width, cap - 2.0 * POPUP_PADDING));
    page.as_widget_mut().layout(&mut tree, &renderer, &limits)
}

/// Lays out `element` with the renderer that the applet draws with, at
/// most `width` wide and with no limit on its height.
pub(super) fn layout_in(
    element: Element<'_, Message>,
    width: f32,
) -> cosmic::iced::core::layout::Node {
    use cosmic::iced::core::widget::Tree;

    let mut element = element;
    let mut tree = Tree::new(element.as_widget());
    let renderer = test_page::renderer();
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits)
}

/// What `element` draws in `theme`, laid out at most `width` wide and
/// drawn as the popup draws it, on the background's text colour: the
/// words and the colour of each text, and the colour of each symbolic
/// glyph, in the order they are drawn.
pub(super) fn colours_in(
    element: Element<'_, Message>,
    width: f32,
    theme: &cosmic::Theme,
) -> (Vec<(String, Color)>, Vec<Color>) {
    drawn_in(element, width, theme, colours_drawn)
}

/// The words and colour of each text that `renderer` drew, and the
/// colour of each symbolic glyph, in the order they were drawn.
fn colours_drawn(renderer: &mut cosmic::Renderer) -> (Vec<(String, Color)>, Vec<Color>) {
    use cosmic::iced::advanced::graphics::{image::Image, text::Text};

    let (mut texts, mut glyphs) = (Vec::new(), Vec::new());
    for layer in renderer.layers() {
        for drawn in layer.text.iter().flat_map(|item| item.as_slice()) {
            if let Text::Paragraph {
                paragraph, color, ..
            } = drawn
            {
                let words = paragraph
                    .upgrade()
                    .map(|p| {
                        let lines = p.buffer().lines.iter().map(|line| line.text());
                        lines.collect::<Vec<_>>().join("\n")
                    })
                    .unwrap_or_default();
                texts.push((words, *color));
            }
        }
        for image in &layer.images {
            if let Image::Vector { svg, .. } = image
                && let Some(color) = svg.color
            {
                glyphs.push(color);
            }
        }
    }
    (texts, glyphs)
}

/// The words and the font size in pixels of each text that `element`
/// draws, laid out at most `width` wide, in the order they are drawn.
pub(super) fn sizes_in(element: Element<'_, Message>, width: f32) -> Vec<(String, f32)> {
    use cosmic::iced::advanced::graphics::text::Text;

    drawn_in(element, width, &cosmic::Theme::dark(), |renderer| {
        let mut sizes = Vec::new();
        for layer in renderer.layers() {
            for drawn in layer.text.iter().flat_map(|item| item.as_slice()) {
                if let Text::Paragraph { paragraph, .. } = drawn
                    && let Some(p) = paragraph.upgrade()
                {
                    let lines = p.buffer().lines.iter().map(|line| line.text());
                    let words = lines.collect::<Vec<_>>().join("\n");
                    sizes.push((words, p.buffer().metrics().font_size));
                }
            }
        }
        sizes
    })
}

/// Draws `element` in `theme`, laid out at most `width` wide and drawn
/// as the popup draws it, on the background's text colour, and hands
/// the renderer to `read`. The drawn texts point at paragraphs that the
/// element's state holds, so they are read while the element lives.
fn drawn_in<T>(
    element: Element<'_, Message>,
    width: f32,
    theme: &cosmic::Theme,
    read: impl FnOnce(&mut cosmic::Renderer) -> T,
) -> T {
    use cosmic::iced::core::widget::Tree;
    use cosmic::iced::core::{layout::Layout, mouse, renderer};

    let mut element = element;
    let mut tree = Tree::new(element.as_widget());
    let mut renderer = test_page::renderer();
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let text = on_background(theme);
    let style = renderer::Style {
        icon_color: text,
        text_color: text,
        scale_factor: 1.0,
    };
    element.as_widget().draw(
        &tree,
        &mut renderer,
        theme,
        &style,
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(node.size()),
    );
    read(&mut renderer)
}

/// A text as it is drawn: its words, the box of its lines, and the box
/// of the pixels its glyphs cover, if any, both in the coordinates of
/// the element it was drawn in.
#[derive(Debug)]
pub(super) struct Ink {
    pub(super) words: String,
    pub(super) lines: Rectangle,
    pub(super) ink: Option<Rectangle>,
}

/// The texts that `element` draws, laid out at most `width` wide, each
/// with the box of its lines and the box of its glyphs as the font
/// rasterises them, in the order they are drawn.
///
/// The layout gives a text only the height of its lines. A glyph that
/// is taller than its line is drawn past that box over whatever the
/// layout put next to it, which the bounds of the layout never show, so
/// the glyphs are rasterised here with the fonts the popup draws with.
pub(super) fn inks_in(element: Element<'_, Message>, width: f32) -> Vec<Ink> {
    use cosmic::iced::advanced::graphics::text::{Text, cosmic_text, font_system};
    use cosmic::iced::core::widget::Tree;
    use cosmic::iced::core::{layout::Layout, mouse, renderer};

    let mut element = element;
    let mut tree = Tree::new(element.as_widget());
    let mut renderer = test_page::renderer();
    let limits = Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let theme = cosmic::Theme::dark();
    let style = renderer::Style {
        icon_color: on_background(&theme),
        text_color: on_background(&theme),
        scale_factor: 1.0,
    };
    element.as_widget().draw(
        &tree,
        &mut renderer,
        &theme,
        &style,
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(node.size()),
    );

    let mut fonts = font_system().write().expect("the font system is usable");
    let mut glyphs = cosmic_text::SwashCache::new();
    let mut out = Vec::new();
    for layer in renderer.layers() {
        for drawn in layer.text.iter().flat_map(|item| item.as_slice()) {
            let Text::Paragraph {
                paragraph,
                position,
                ..
            } = drawn
            else {
                continue;
            };
            let Some(paragraph) = paragraph.upgrade() else {
                continue;
            };
            let buffer = paragraph.buffer();
            let words = buffer.lines.iter().map(|line| line.text());
            let words = words.collect::<Vec<_>>().join("\n");
            let (mut lines, mut ink): (Option<Rectangle>, Option<Rectangle>) = (None, None);
            for run in buffer.layout_runs() {
                let line = Rectangle {
                    x: position.x,
                    y: position.y + run.line_top,
                    width: run.line_w,
                    height: run.line_height,
                };
                lines = Some(lines.map_or(line, |l| l.union(&line)));
                for glyph in run.glyphs {
                    let physical = glyph.physical((0.0, 0.0), 1.0);
                    let Some(image) = glyphs.get_image(fonts.raw(), physical.cache_key) else {
                        continue;
                    };
                    let place = image.placement;
                    if place.width == 0 || place.height == 0 {
                        continue;
                    }
                    let covered = Rectangle {
                        x: position.x + (physical.x + place.left) as f32,
                        y: position.y + run.line_y + (physical.y - place.top) as f32,
                        width: place.width as f32,
                        height: place.height as f32,
                    };
                    ink = Some(ink.map_or(covered, |i| i.union(&covered)));
                }
            }
            if let Some(lines) = lines {
                out.push(Ink { words, lines, ink });
            }
        }
    }
    out
}

/// Asserts that `element`, laid out at most `width` wide, draws the
/// glyphs of each text inside the box of the text's own lines, and that
/// no two texts cover the same pixels. A glyph's pixels are whole, so
/// they may reach a pixel past the exact edge of its line.
pub(super) fn assert_no_text_over_another(element: Element<'_, Message>, width: f32) {
    const PIXEL: f32 = 1.0;
    let drawn = inks_in(element, width);
    let inked: Vec<(&Ink, Rectangle)> = drawn
        .iter()
        .filter_map(|text| text.ink.map(|ink| (text, ink)))
        .collect();
    assert!(!inked.is_empty(), "no text is drawn");
    for (text, ink) in &inked {
        let (top, bottom) = (text.lines.y, text.lines.y + text.lines.height);
        assert!(
            ink.y >= top - PIXEL && ink.y + ink.height <= bottom + PIXEL,
            "the glyphs of {:?} leave their lines: {text:?}",
            text.words
        );
    }
    for (at, (one, ink)) in inked.iter().enumerate() {
        for (other, other_ink) in &inked[at + 1..] {
            assert!(
                ink.intersection(other_ink).is_none(),
                "{:?} and {:?} are drawn over each other: {one:?} {other:?}",
                one.words,
                other.words
            );
        }
    }
}

/// The bounds of the innermost parts of a layout, the texts and icons,
/// in the order they were added and in the coordinates of `node`'s
/// parent.
pub(super) fn leaves(node: &cosmic::iced::core::layout::Node) -> Vec<Rectangle> {
    fn collect(node: &cosmic::iced::core::layout::Node, x: f32, y: f32, out: &mut Vec<Rectangle>) {
        let bounds = node.bounds();
        let (x, y) = (x + bounds.x, y + bounds.y);
        if node.children().is_empty() {
            out.push(Rectangle { x, y, ..bounds });
        }
        for child in node.children() {
            collect(child, x, y, out);
        }
    }
    let mut out = Vec::new();
    collect(node, 0.0, 0.0, &mut out);
    out
}

/// The forecast page of the recorded Denver forecast, at the time of
/// its making, in the forecast's own time zone.
pub(super) fn denver_page() -> ForecastView {
    let model = crate::provider::sample_model();
    let zone = texts::place_zone(model.time_zone.as_deref(), None);
    popup::forecast_view(&popup::Inputs {
        model: Some(&model),
        zone: &zone,
        ..page_inputs(model.now)
    })
}

// The popup's frame takes its colours and corners from the theme, dark
// or light: the background colour, a 1 px border in the divider colour,
// the medium radius, and the colour for content on the background.
#[test]
fn the_popup_frame_follows_the_theme() {
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let colours = theme.cosmic();
        let style = applet_window::popup_frame(&theme);
        assert_eq!(
            style.background,
            Some(cosmic::iced::Background::Color(colours.bg_color().into()))
        );
        assert_eq!(style.border.color, colours.bg_divider().into());
        assert_eq!(style.border.width, 1.0);
        assert_eq!(style.border.radius, colours.corner_radii.radius_m.into());
        assert_eq!(style.text_color, Some(colours.on_bg_color().into()));
        assert_eq!(style.icon_color, Some(colours.on_bg_color().into()));
    }
}

/// The panel of the recorded Dallas answer with its one Freeze Warning,
/// at the time of the answer: with the Denver forecast or with none,
/// and after a failed round or not.
fn alert_panels() -> Vec<view::Panel> {
    let fetched = at("2026-11-24T20:36:49Z");
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    let model = crate::provider::sample_model();
    let error = crate::provider::ProviderError::Network;
    let states = [
        (Some(&model), None),
        (None, Some(&error)),
        (Some(&model), Some(&error)),
    ];
    states
        .into_iter()
        .map(|(model, error)| {
            let state = view::State {
                alerts: crate::refresh::PlaceAlerts::Listed(&alerts),
                place: Some((39.74, -104.99)),
                ..crate::test_inputs::panel_state(crate::refresh::Data::of(model, error))
            };
            view::panel(&state, fetched)
        })
        .collect()
}

/// The bounds of the parts of the button's content, in the order they
/// are drawn, laid out for `layout` at the panel size `size`.
fn laid_out_parts(layout: Layout, size: PanelSize, shown: &view::Panel) -> Vec<Rectangle> {
    let drawn = drawn_metrics(size.metrics(), shown, false);
    leaves(&layout_in(
        button_content(layout, drawn, shown, None),
        f32::INFINITY,
    ))
}

/// The weather icon of `shown` in its frame with the alert badge.
fn badged_handle(shown: &view::Panel) -> widget::icon::Handle {
    let file = view::badged_file(shown.icon);
    let bytes = crate::icons::badged(crate::icons::bytes(file).unwrap(), "#E5484D", "#1B1B1B");
    widget::icon::from_svg_bytes(bytes)
}

/// The bounds of the parts of the button's content with the weather
/// icon drawn in its badged frame.
fn laid_out_badged(layout: Layout, size: PanelSize, shown: &view::Panel) -> Vec<Rectangle> {
    let drawn = drawn_metrics(size.metrics(), shown, true);
    leaves(&layout_in(
        button_content(layout, drawn, shown, Some(badged_handle(shown))),
        f32::INFINITY,
    ))
}

/// The size of the whole panel button, paddings included, on a panel
/// at `anchor` of the size `size`, in the plain or the badged frame.
fn laid_out_button(anchor: Anchor, size: PanelSize, shown: &view::Panel, badged: bool) -> Size {
    let handle = badged.then(|| badged_handle(shown));
    layout_in(
        panel_button(anchor, size.metrics(), shown, handle).into(),
        f32::INFINITY,
    )
    .size()
}

/// The length of `size` in the direction in which the button's parts
/// stand one after the other: the width of a row, the height of a
/// column.
fn stacked_length(layout: Layout, size: Size) -> f32 {
    match layout {
        Layout::Row => size.width,
        Layout::Column => size.height,
    }
}

/// The paddings (horizontal, vertical) of the laid-out button `button`
/// round its parts: the space before the first part along the row or
/// the column, and half of what the button has across it beyond its
/// largest part.
fn laid_out_padding(layout: Layout, button: Size, parts: &[Rectangle]) -> (f32, f32) {
    let widest = parts.iter().map(|p| p.width).fold(0.0, f32::max);
    let tallest = parts.iter().map(|p| p.height).fold(0.0, f32::max);
    match layout {
        Layout::Row => (parts[0].x, (button.height - tallest) / 2.0),
        Layout::Column => ((button.width - widest) / 2.0, parts[0].y),
    }
}

// On a top and a left panel of each named size and of the custom sizes
// 16, 40, 48, 49, 56 and 400, the button draws a weather file at the
// icon box plus twice the growth, inside paddings smaller by the
// growth, and the theme's warning icon at the box inside the paddings
// of the plain size table. Along the row or the column the two buttons
// are equally long, and the window starts at the box plus twice the
// plain paddings.
#[test]
fn a_weather_file_is_drawn_past_the_box_and_the_warning_icon_at_it() {
    let panels = alert_panels();
    let unmarked = |shown: &view::Panel| view::Panel {
        mark: None,
        ..shown.clone()
    };
    // The two buttons differ only in the icon, so that their lengths
    // can be compared.
    let file = unmarked(&panels[0]);
    assert!(matches!(file.icon, view::Icon::File(_)), "{file:?}");
    let warning = view::Panel {
        icon: panels[1].icon,
        ..file.clone()
    };
    assert_eq!(warning.icon, view::Icon::Theme("dialog-warning-symbolic"));
    // Each size with the drawn size of a weather file and its paddings
    // along and across the panel.
    let sizes = [
        (PanelSize::XS, 20, 6, 4),
        (PanelSize::S, 26, 7, 5),
        (PanelSize::M, 32, 8, 4),
        (PanelSize::L, 42, 9, 5),
        (PanelSize::XL, 62, 9, 5),
        (PanelSize::Custom(16), 20, 10, 6),
        (PanelSize::Custom(40), 52, 6, 2),
        (PanelSize::Custom(48), 62, 5, 1),
        (PanelSize::Custom(49), 65, 4, 0),
        (PanelSize::Custom(56), 72, 4, 0),
        (PanelSize::Custom(400), 144, 4, 0),
    ];
    for anchor in [Anchor::Top, Anchor::Left] {
        let layout = applet_window::layout(anchor);
        for (size, drawn, along, across) in sizes {
            let boxed = size.metrics();
            let grown = Metrics {
                icon: drawn,
                padding_along: along,
                padding_across: across,
                text: boxed.text,
            };
            let mut lengths = Vec::new();
            for (shown, expected) in [(&file, grown), (&warning, boxed)] {
                let button = laid_out_button(anchor, size, shown, false);
                let parts = leaves(&layout_in(
                    panel_button(anchor, boxed, shown, None).into(),
                    f32::INFINITY,
                ));
                let side = f32::from(expected.icon);
                assert_eq!((parts[0].width, parts[0].height), (side, side), "{size:?}");
                let (horizontal, vertical) = applet_window::button_padding(anchor, expected);
                assert_eq!(
                    laid_out_padding(layout, button, &parts),
                    (f32::from(horizontal), f32::from(vertical)),
                    "{anchor:?} {size:?} {shown:?}"
                );
                lengths.push(stacked_length(layout, button));
            }
            assert_eq!(lengths[0], lengths[1], "{anchor:?} {size:?}");
            let (horizontal, vertical) = applet_window::button_padding(anchor, boxed);
            let first = applet_window::window_settings(&PanelInputs {
                size,
                anchor,
                ..PanelInputs::default()
            })
            .size;
            let icon = f32::from(boxed.icon);
            assert_eq!(
                first,
                Size::new(
                    icon + 2.0 * f32::from(horizontal),
                    icon + 2.0 * f32::from(vertical)
                ),
                "{anchor:?} {size:?}"
            );
        }
    }
}

// With the Dallas Freeze Warning active, the panel button holds the
// weather icon and the text only, on a top panel in a row and on a left
// panel in a column: with a forecast, with no forecast after a failed
// round (where the weather icon is the theme's warning icon), and with
// a forecast after a failed round. No second icon stands beside the
// weather icon, in either frame: the badged frame takes the icon's
// place, and where the plain frame is a weather file the parts sit
// where they sit with no alert. The badged frame of the warning icon is
// a weather file, drawn at the weather file's size, and the button
// keeps its length along the row or the column.
#[test]
fn with_an_active_alert_the_button_holds_one_icon_and_the_text() {
    let panels = alert_panels();
    assert_eq!(panels[1].icon, view::Icon::Theme("dialog-warning-symbolic"));
    for shown in &panels {
        assert!(shown.mark.is_some(), "an active alert");
    }
    for anchor in [Anchor::Top, Anchor::Left] {
        let layout = applet_window::layout(anchor);
        for size in [PanelSize::S, PanelSize::XL] {
            for shown in &panels {
                let unmarked = view::Panel {
                    mark: None,
                    ..shown.clone()
                };
                let before = laid_out_parts(layout, size, &unmarked);
                let length =
                    stacked_length(layout, laid_out_button(anchor, size, &unmarked, false));
                for (parts, badged) in [
                    (laid_out_parts(layout, size, shown), false),
                    (laid_out_badged(layout, size, shown), true),
                ] {
                    let side = f32::from(drawn_metrics(size.metrics(), shown, badged).icon);
                    assert_eq!(parts.len(), 2, "{anchor:?} {shown:?}");
                    assert_eq!((parts[0].width, parts[0].height), (side, side));
                    if drawn_metrics(size.metrics(), shown, badged)
                        == drawn_metrics(size.metrics(), &unmarked, false)
                    {
                        assert_eq!(parts, before, "{anchor:?} {shown:?}");
                    }
                    let button = laid_out_button(anchor, size, shown, badged);
                    assert_eq!(
                        stacked_length(layout, button),
                        length,
                        "{anchor:?} {shown:?}"
                    );
                }
            }
        }
    }
    assert_eq!(applet_window::layout(Anchor::Top), Layout::Row);
    assert_eq!(applet_window::layout(Anchor::Left), Layout::Column);
}

// A symbolic icon of the button, such as the theme's warning icon of a
// panel with no forecast, is drawn in the theme's colour for content on
// the background, in a dark and a light theme alike.
#[test]
fn a_symbolic_icon_takes_the_colour_for_content_of_the_theme() {
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let drawn = match on_background_icon() {
            theme::Svg::Custom(style) => style(&theme).color,
            theme::Svg::Default => None,
        };
        assert_eq!(
            drawn,
            Some(theme.cosmic().background(theme.transparent).on.into())
        );
    }
}

/// The badged frame as last made: its file, level and ring.
fn kept_badge(applet: &Sundog) -> Option<(&'static str, Level, String)> {
    let kept = applet.badged.borrow();
    kept.as_ref().map(|b| (b.file, b.level, b.ring.clone()))
}

/// The frame that the button draws now.
pub(super) fn drawn_frame(applet: &Sundog) -> Frame {
    let _ = applet.view();
    applet.shown_frame.get().expect("the view sets the frame")
}

/// The bytes of the picture that the button draws now in place of the
/// weather icon, read from the handle that the view hands the button;
/// none while it draws the plain icon.
pub(super) fn drawn_picture(applet: &Sundog) -> Option<Vec<u8>> {
    use cosmic::iced::core::svg;
    let _ = applet.view();
    let handle = applet.shown_marked.borrow().clone()?;
    let widget::icon::Data::Svg(picture) = handle.data else {
        panic!("the marked frames are drawn from SVG bytes");
    };
    match picture.data() {
        svg::Data::Bytes(bytes) => Some(bytes.to_vec()),
        svg::Data::Path(path) => panic!("a marked frame read from {path:?}"),
    }
}

/// Shows the panel button's tooltip as it shows once the pointer has
/// rested on the button: the view draws the button, the widget hands
/// the applet the action that opens the tooltip's popup, and the delay
/// that this starts ends at once. Gives the tooltip's text.
pub(super) fn show_tooltip(applet: &mut Sundog) -> String {
    let _ = applet.view();
    let anchor = applet.panel.anchor;
    let parent = applet.core.main_window_id().unwrap();
    let open = cosmic::surface::action::app_popup::<Sundog>(
        |_| cosmic::surface::action::LiveSettings::default(),
        move |_| applet_window::tooltip_settings(anchor, parent, *TOOLTIP_WINDOW, button()),
        None,
    );
    applet.send(Message::TooltipEntered(open.clone()));
    if let HintState::Waiting(number) = applet.hint.state {
        applet.send(Message::TooltipDelayEnded(number, open));
    }
    applet.shown_tooltip.borrow().clone()
}

// With the Dallas Freeze Warning active and the clear Denver forecast,
// the badged frame is made once from the icon file, the level and the
// theme's background, and not again over 30 s of blinking frames. It
// is made again only when one of the three changes: another ring,
// another level, another file. With no forecast after a failed round,
// whose weather icon is the theme's warning icon, the badged frame is
// the file for nothing to show with the badge. Both applets choose the
// badge for the blink before the alert list comes, because the default
// blink alternates the weather icon with the large "!" and so never
// shows the badged frame; only a blink of the badge shows it again at
// each period.
#[test]
fn the_badged_frame_is_made_once_for_each_file_level_and_ring() {
    let choose_badge = |applet: &mut Sundog| {
        let settings = Settings {
            alert_icon: AlertIcon::Badge,
            ..applet.settings_in_force().clone()
        };
        watched(applet, settings);
    };
    let (mut applet, _) = denver_applet();
    choose_badge(&mut applet);
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    applet.refresh.hold_alerts(Some(alerts.clone()), None);
    applet.send(Message::Blink);
    assert_eq!(drawn_frame(&applet), Frame::Badged);
    let view::Icon::File(file) = drawn_icon(&applet) else {
        panic!("a theme icon with a forecast");
    };
    let ring = ring_colour(&cosmic::theme::active());
    assert_eq!(
        kept_badge(&applet),
        Some((file, Level::Severe, ring.clone()))
    );
    assert_eq!(applet.badged_made.get(), 1);
    let mut frames = BTreeSet::new();
    for second in 1..=30 {
        set_wall(fetched.plus(second));
        applet.send(Message::Blink);
        frames.insert(format!("{:?}", drawn_frame(&applet)));
    }
    assert_eq!(frames.len(), 2);
    assert_eq!(applet.badged_made.get(), 1);

    let _ = applet.badged_handle(file, Level::Severe, "#E9E9E9".to_owned());
    assert_eq!(applet.badged_made.get(), 2);
    let _ = applet.badged_handle(file, Level::Severe, "#E9E9E9".to_owned());
    let _ = applet.badged_handle(file, Level::Moderate, "#E9E9E9".to_owned());
    assert_eq!(applet.badged_made.get(), 3);
    let _ = applet.badged_handle("snow.svg", Level::Moderate, "#E9E9E9".to_owned());
    assert_eq!(applet.badged_made.get(), 4);

    let (mut failed, _) = failed_applet();
    choose_badge(&mut failed);
    set_wall(fetched);
    failed.refresh.hold_alerts(Some(alerts), None);
    let _ = failed.update(Message::Blink);
    assert_eq!(
        drawn_icon(&failed),
        view::Icon::Theme("dialog-warning-symbolic")
    );
    assert_eq!(drawn_frame(&failed), Frame::Badged);
    assert_eq!(
        kept_badge(&failed),
        Some(("unknown.svg", Level::Severe, ring))
    );
}

/// The large "!" of each colour as kept: its fill and its bytes.
fn kept_large(applet: &Sundog) -> Vec<(&'static str, &'static [u8])> {
    let kept = applet.large.borrow();
    kept.iter().map(|large| (large.fill, large.bytes)).collect()
}

// With the Dallas Freeze Warning, a severe alert, not read and no file
// that chooses what the blink shows, the blink alternates the weather
// icon with the large red "!", whose handle is made once from the
// expected file's bytes and not again over 30 s of frames. An amber or
// a grey "!" is made once each as well, and the red one is not made
// again. With no forecast after a failed round, whose weather icon is
// the theme's warning icon, the blink shows the same large "!", made
// from the same bytes, since its bytes owe nothing to the icon.
#[test]
fn the_large_exclamation_mark_is_made_once_for_each_colour() {
    let large_file = |file: &str| {
        std::fs::read(crate::testing::overlay(&format!(
            "expected/icons/large/{file}"
        )))
        .unwrap()
    };
    let red = large_file("large-red.svg");
    let (mut applet, _) = denver_applet();
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    applet.refresh.hold_alerts(Some(alerts.clone()), None);
    applet.send(Message::Blink);
    assert_eq!(drawn_frame(&applet), Frame::Large);
    assert!(matches!(drawn_icon(&applet), view::Icon::File(_)));
    assert_eq!(applet.large_made.get(), 1);
    let mut frames = BTreeSet::new();
    for second in 1..=30 {
        set_wall(fetched.plus(second));
        applet.send(Message::Blink);
        frames.insert(format!("{:?}", drawn_frame(&applet)));
    }
    assert_eq!(
        frames,
        BTreeSet::from(["Large".to_owned(), "Plain".to_owned()])
    );
    assert_eq!(applet.large_made.get(), 1);
    assert_eq!(applet.badged_made.get(), 0);
    assert_eq!(kept_large(&applet), [("#E5484D", red.as_slice())]);

    let _ = applet.large_handle(Level::Moderate);
    let _ = applet.large_handle(Level::Minor);
    let _ = applet.large_handle(Level::Unknown);
    let _ = applet.large_handle(Level::Extreme);
    assert_eq!(applet.large_made.get(), 3);
    let kept = kept_large(&applet);
    assert_eq!(kept[1].1, large_file("large-amber.svg").as_slice());
    assert_eq!(kept[2].1, large_file("large-grey.svg").as_slice());

    let (mut failed, _) = failed_applet();
    set_wall(fetched);
    failed.refresh.hold_alerts(Some(alerts), None);
    let _ = failed.update(Message::Blink);
    assert_eq!(
        drawn_icon(&failed),
        view::Icon::Theme("dialog-warning-symbolic")
    );
    assert_eq!(drawn_frame(&failed), Frame::Large);
    assert_eq!(kept_large(&failed), [("#E5484D", red.as_slice())]);
    assert_eq!(failed.badged_made.get(), 0);
}

/// The bytes that an icon handle made from bytes draws.
fn handle_bytes(handle: &widget::icon::Handle) -> Vec<u8> {
    use cosmic::iced::core::svg::Data;
    match &handle.data {
        widget::icon::Data::Svg(svg) => match svg.data() {
            Data::Bytes(bytes) => bytes.to_vec(),
            Data::Path(path) => panic!("the handle reads {path:?}"),
        },
        _ => panic!("the handle is no SVG"),
    }
}

// The pictures of the item of the alert icon on the settings page
// follow the panel. With no alert they are red over the weather icon
// that the panel shows; with the Dallas Freeze Warning they take the
// level of the panel's mark, and the badged picture has the bytes of
// the panel's own badged frame, ringed in the theme's background, and
// the large one those of the panel's large "!". With no forecast after
// a failed round the badge is drawn on the file for nothing to show,
// in place of the theme's warning icon, as the panel draws it.
#[test]
fn the_pictures_of_the_alert_icon_are_the_frames_of_the_panel() {
    crate::i18n::testing::english();
    let fetched = at("2026-11-24T20:36:49Z");
    let (mut applet, _) = denver_applet();
    set_wall(fetched);
    let file = view::badged_file(drawn_icon(&applet));
    assert!(
        file.ends_with(".svg") && file != crate::icons::UNKNOWN,
        "{file}"
    );
    let pictures = applet.settings_view().alert_icon.pictures;
    assert_eq!(pictures, page::AlertPictures { level: None, file });
    assert_eq!(pictures.colour(), Level::Severe);

    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    applet.refresh.hold_alerts(Some(alerts.clone()), None);
    let mark = applet
        .panel_view(fetched)
        .mark
        .expect("the alert is active");
    let pictures = applet.settings_view().alert_icon.pictures;
    assert_eq!(
        pictures,
        page::AlertPictures {
            level: Some(mark.level),
            file
        }
    );
    let ring = ring_colour(&cosmic::theme::active());
    let [large, badged] = settings_ui::alert_icon_pictures(pictures, &ring);
    let panel_badged = applet.badged_handle(file, mark.level, ring.clone());
    assert!(badged == handle_bytes(&panel_badged));
    assert!(large == handle_bytes(&applet.large_handle(mark.level)));

    let (mut failed, _) = failed_applet();
    set_wall(fetched);
    failed.refresh.hold_alerts(Some(alerts), None);
    assert_eq!(
        drawn_icon(&failed),
        view::Icon::Theme("dialog-warning-symbolic")
    );
    let pictures = failed.settings_view().alert_icon.pictures;
    assert_eq!(pictures.file, crate::icons::UNKNOWN);
    let [_, badged] = settings_ui::alert_icon_pictures(pictures, &ring);
    let panel_badged = failed.badged_handle(crate::icons::UNKNOWN, mark.level, ring);
    assert!(badged == handle_bytes(&panel_badged));
}

// At each panel size, on a panel along the top and at the side, the
// large "!" is drawn at the size of a weather file, larger than the
// icon box, whether the weather icon is a weather file or the theme's
// warning icon after a failed round; and the button keeps its length
// along the panel in each of the three frames, so nothing jumps as the
// mark blinks. Where the weather icon is a weather file, the paddings
// are the same in every frame and the whole button keeps its size.
#[test]
fn the_large_exclamation_mark_has_the_size_of_a_weather_file_and_keeps_the_button_size() {
    let panels = alert_panels();
    assert!(
        panels
            .iter()
            .any(|p| matches!(p.icon, view::Icon::Theme(_)))
    );
    assert!(panels.iter().any(|p| matches!(p.icon, view::Icon::File(_))));
    let large = widget::icon::from_svg_bytes(crate::icons::large_mark(Level::Severe));
    let mut compared = 0;
    for anchor in [Anchor::Top, Anchor::Left] {
        let layout = applet_window::layout(anchor);
        for size in [
            PanelSize::XS,
            PanelSize::S,
            PanelSize::M,
            PanelSize::L,
            PanelSize::XL,
        ] {
            let weather = f32::from(size.metrics().for_weather_file().icon);
            assert!(weather > f32::from(size.metrics().icon), "{size:?}");
            for shown in &panels {
                let drawn = drawn_metrics(size.metrics(), shown, true);
                let parts = leaves(&layout_in(
                    button_content(layout, drawn, shown, Some(large.clone())),
                    f32::INFINITY,
                ));
                assert_eq!(parts.len(), 2, "{anchor:?} {size:?} {shown:?}");
                assert_eq!(
                    (parts[0].width, parts[0].height),
                    (weather, weather),
                    "{anchor:?} {size:?} {shown:?}"
                );
                let button = |handle: Option<widget::icon::Handle>| {
                    layout_in(
                        panel_button(anchor, size.metrics(), shown, handle).into(),
                        f32::INFINITY,
                    )
                    .size()
                };
                let plain = button(None);
                for marked in [large.clone(), badged_handle(shown)] {
                    let drawn = button(Some(marked));
                    assert_eq!(
                        stacked_length(layout, drawn),
                        stacked_length(layout, plain),
                        "{anchor:?} {size:?} {shown:?}"
                    );
                    if matches!(shown.icon, view::Icon::File(_)) {
                        assert_eq!(drawn, plain, "{anchor:?} {size:?} {shown:?}");
                    }
                }
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 2 * 5 * panels.len());
}

/// How many subscriptions the applet holds now.
fn subscriptions(applet: &Sundog) -> usize {
    cosmic::iced::advanced::subscription::into_recipes(applet.subscription()).len()
}

// With the Dallas Freeze Warning not read, the default blink of 2 s and
// no file that chooses what it blinks, the button shows the large "!"
// from the moment the alert comes, the plain frame 2 s later and the
// large "!" 4 s later, on a test clock, with the timer of the blink as
// one more subscription. A new level keeps the cycle where it is.
// Opening the popup at a moment of the plain frame makes the warning
// read: the badge shows at once and stays, with no timer, through the
// event of its opened statement and the close. An update of the
// warning, with a new ID, blinks again from the large "!"; the
// settings `Steady` and `Off`, applied with no restart, show the badge
// alone or the plain icon, with no timer. At each of these frames the
// button draws, byte for byte, the large "!" of the alert's colour,
// the weather icon with the badge of that colour, or nothing in place
// of the plain icon.
#[test]
fn the_mark_blinks_from_the_large_exclamation_mark_only_while_an_alert_is_unread() {
    let shows = |applet: &Sundog, frame: Frame, level: Level| {
        let expected = match frame {
            Frame::Plain => None,
            Frame::Large => Some(crate::icons::large_mark(level).to_vec()),
            Frame::Badged => Some(badged_bytes(
                view::badged_file(drawn_icon(applet)),
                level,
                &ring_colour(&cosmic::theme::active()),
            )),
        };
        assert_eq!(drawn_frame(applet), frame);
        assert!(drawn_picture(applet) == expected, "{frame:?} {level:?}");
    };
    let (mut applet, _) = denver_applet();
    let without = subscriptions(&applet);
    let t0 = at("2026-11-24T20:36:49Z");
    set_wall(t0);
    applet.send(Message::Blink);
    assert_eq!(drawn_frame(&applet), Frame::Plain);
    assert_eq!(subscriptions(&applet), without);

    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", t0);
    let id = alerts.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(alerts.clone()), None);
    applet.send(Message::Blink);
    assert_eq!(subscriptions(&applet), without + 1);
    let at_second = |applet: &mut Sundog, second: i64| {
        set_wall(t0.plus(second));
        applet.send(Message::Blink);
        drawn_frame(applet)
    };
    assert_eq!(at_second(&mut applet, 0), Frame::Large);
    shows(&applet, Frame::Large, Level::Severe);
    assert_eq!(at_second(&mut applet, 1), Frame::Large);
    assert_eq!(at_second(&mut applet, 2), Frame::Plain);
    assert_eq!(at_second(&mut applet, 3), Frame::Plain);
    assert_eq!(at_second(&mut applet, 4), Frame::Large);

    let mut moderate = alerts.clone();
    moderate.alerts[0].level = Level::Moderate;
    set_wall(t0.plus(15));
    applet.refresh.hold_alerts(Some(moderate.clone()), None);
    applet.send(Message::Blink);
    assert_eq!(drawn_frame(&applet), Frame::Plain);
    assert_eq!(at_second(&mut applet, 20), Frame::Large);
    shows(&applet, Frame::Large, Level::Moderate);

    assert_eq!(at_second(&mut applet, 24), Frame::Large);
    assert_eq!(at_second(&mut applet, 26), Frame::Plain);
    applet.send(Message::Pressed(button()));
    assert!(applet.refresh.viewed().contains(&id));
    assert_eq!(subscriptions(&applet), without);
    assert_eq!(drawn_frame(&applet), Frame::Badged);
    shows(&applet, Frame::Badged, Level::Moderate);
    assert_eq!(at_second(&mut applet, 27), Frame::Badged);
    applet.send(Message::StatementOpened(id.clone()));
    assert_eq!(at_second(&mut applet, 30), Frame::Badged);
    applet.send(Message::Pressed(button()));
    assert_eq!(at_second(&mut applet, 31), Frame::Badged);
    shows(&applet, Frame::Badged, Level::Moderate);

    let mut update = moderate;
    update.alerts[0].id = format!("{id}.update");
    // The new blink starts at second 38, when a cycle kept from second
    // 0 would show the plain frame, so only a new cycle shows the
    // large "!" there and the plain frame 2 s later.
    set_wall(t0.plus(38));
    applet.refresh.hold_alerts(Some(update), None);
    applet.send(Message::Blink);
    assert!(!applet.refresh.viewed().contains(&id));
    assert_eq!(subscriptions(&applet), without + 1);
    assert_eq!(at_second(&mut applet, 38), Frame::Large);
    assert_eq!(at_second(&mut applet, 40), Frame::Plain);

    for (mark, frame) in [
        (crate::config::AlertMark::Steady, Frame::Badged),
        (crate::config::AlertMark::Off, Frame::Plain),
    ] {
        let settings = Settings {
            alert_mark: mark,
            ..crate::refresh::tests::denver_settings()
        };
        watched(&mut applet, settings);
        assert_eq!(applet.settings_in_force().alert_mark, mark);
        assert_eq!(subscriptions(&applet), without, "{mark:?}");
        for second in [40, 43, 46] {
            assert_eq!(at_second(&mut applet, second), frame, "{mark:?}");
        }
        shows(&applet, frame, Level::Moderate);
    }
}

pub(super) use crate::test_values::time_of as at;

/// Answers the read at start with the settings that the applet holds.
/// A test applet gets its settings straight from the refresh, and the
/// watch of the settings applies nothing until this answer has come.
pub(super) fn start_watch(applet: &mut Sundog) {
    let settings = applet.refresh.settings().cloned().unwrap_or_default();
    applet.send(Message::Started(settings, Viewed::default()));
}

/// Hands `settings` to the applet as a reading of the watch of the
/// settings and lets its quiet time pass. The read at start is answered
/// first when it has not been, so that the reading can apply.
pub(super) fn watched(applet: &mut Sundog, settings: Settings) {
    if matches!(applet.watch.state, watch::WatchState::Starting { .. }) {
        start_watch(applet);
    }
    applet.send(Message::Watched(settings));
    applet.send(Message::Settled(applet.watch.last));
}

/// The forecast page of the Denver forecast, or of no forecast, with the
/// Ocean Shores alerts of the time of their answer.
pub(super) fn page_with_alerts(model: Option<&crate::provider::Forecast>) -> ForecastView {
    let fetched = at("2026-11-24T20:36:49Z");
    let alerts =
        crate::provider::sample_alerts_v02("alerts/live/ocean-shores-several.json", fetched);
    let zone = texts::place_zone(Some("America/Los_Angeles"), None);
    let place = Some("46.97,-124.16");
    popup::forecast_view(&popup::Inputs {
        model,
        place,
        zone: &zone,
        alerts: Some(&alerts),
        cards: &new_cards(Some(&alerts), place, fetched),
        ..page_inputs(fetched)
    })
}

// The muted style of the error line under the alert cards is the
// theme's colour for text on the background at alpha 0.7, in a dark and
// in a light theme.
#[test]
fn the_muted_style_is_the_text_colour_at_reduced_opacity() {
    for theme in [cosmic::Theme::dark(), cosmic::Theme::light()] {
        let text = on_background(&theme);
        let got = muted(&theme);
        assert_eq!((got.r, got.g, got.b), (text.r, text.g, text.b));
        assert_eq!(got.a, 0.7);
        assert_eq!(muted_text(&theme).color, Some(got));
    }
}

// The alert block is drawn first in the body: before the card of the
// current conditions with a forecast, and before the card that says
// why there is none without one. With no alert block the body is as it
// was.
#[test]
fn the_alert_block_comes_first_in_the_body() {
    use forecast::{BodyPart, body_line, body_parts};
    let model = crate::provider::sample_model();
    let cards = [BodyPart::Conditions, BodyPart::Hours, BodyPart::Days];
    let with_model = body_parts(&page_with_alerts(Some(&model)));
    assert_eq!(with_model[0], BodyPart::Alerts);
    assert_eq!(with_model[1..], cards);
    assert_eq!(
        body_parts(&page_with_alerts(None)),
        [BodyPart::Alerts, BodyPart::Message]
    );
    assert_eq!(body_parts(&denver_page()), cards);
    assert_eq!(
        body_line(&page_with_alerts(Some(&model))),
        "Alerts (5 active), conditions, hours, days"
    );
}

// An open alert card of the longest full statement, laid out at the
// width of the popup's content: every text and the button stay inside
// that width, a long paragraph wraps onto more lines than a short one,
// and the open card has one text more for each part of its statement
// than the closed one: the headline, each label and paragraph, both
// texts of each time and the sender.
#[test]
fn an_open_alert_card_wraps_its_full_statement_to_the_popup() {
    let page = page_with_alerts(None);
    let card = page
        .alerts
        .cards
        .iter()
        .max_by_key(|card| {
            let statement = &card.statement;
            statement
                .description
                .iter()
                .chain(&statement.instruction)
                .map(String::len)
                .sum::<usize>()
        })
        .unwrap();
    let width = applet_window::POPUP_WIDTH - 2.0 * POPUP_PADDING;
    let open = popup::AlertCard {
        expanded: true,
        button: popup::HIDE_STATEMENT.to_owned(),
        ..card.clone()
    };
    let statement = &card.statement;
    assert!(statement.headline.is_some() && statement.area.is_some());
    assert!(statement.issued_by.is_some());
    assert!(!statement.description.is_empty() && !statement.instruction.is_empty());
    let parts = 1
        + 1
        + statement.description.len()
        + 1
        + statement.instruction.len()
        + 1
        + 2 * statement.times.len()
        + 2
        + 1;
    let closed = leaves(&layout_in(alerts::alert_card(card), width));
    let opened = leaves(&layout_in(alerts::alert_card(&open), width));
    // The divider over the statement is one part more.
    assert_eq!(opened.len(), closed.len() + parts + 1);
    for leaf in &opened {
        assert!(
            leaf.x >= 0.0 && leaf.x + leaf.width <= width + 0.5,
            "{leaf:?}"
        );
    }
    let tallest = opened.iter().map(|leaf| leaf.height).fold(0.0, f32::max);
    let shortest = opened
        .iter()
        .map(|leaf| leaf.height)
        .fold(f32::MAX, f32::min);
    assert!(tallest >= 2.0 * shortest, "{tallest} {shortest}");
}

// The popup opens on a place with the five Ocean Shores alerts, every
// card collapsed. A press on the first card's button opens that card
// only and its button reads `Hide full statement`; a press on the
// second card opens it too. Both stay open through a tick and through a
// new alert list that still holds them. The tick past the end of the
// first alert removes its card while the popup stays open, and the
// second card stays open. A list without the second alert forgets it:
// when it comes back, its card is collapsed. A second press closes a
// card. Closed and opened again, the popup has every card collapsed. No
// press starts a round.
#[test]
fn an_alert_card_opens_alone_and_every_card_is_closed_at_the_next_opening() {
    crate::i18n::testing::english();
    let mut applet = idle_applet(Anchor::Top);
    applet.wall = test_wall;
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);
    let ocean_shores = |fetched_at: Time| {
        crate::provider::sample_alerts_v02("alerts/live/ocean-shores-several.json", fetched_at)
    };
    applet
        .refresh
        .hold_alerts(Some(ocean_shores(fetched)), None);
    applet.send(Message::Pressed(button()));
    let open = applet.popup.surface().expect("a press opens the popup");

    let rows = |applet: &Sundog| -> Vec<(String, bool)> {
        page_of(applet)
            .alerts
            .cards
            .iter()
            .map(|card| (card.id.clone(), card.expanded))
            .collect()
    };
    let first = rows(&applet);
    assert_eq!(first.len(), 5);
    assert!(first.iter().all(|(_, expanded)| !expanded));
    let (warning, last) = (first[0].0.clone(), first[1].0.clone());
    let opened = |applet: &Sundog| -> Vec<String> {
        rows(applet)
            .into_iter()
            .filter_map(|(id, expanded)| expanded.then_some(id))
            .collect()
    };
    let press = |applet: &mut Sundog, id: &str| {
        let job = applet.refresh.running_job();
        applet.send(Message::CardPressed(id.to_owned()));
        assert_eq!(applet.refresh.running_job(), job, "a press started a round");
    };

    press(&mut applet, &warning);
    assert_eq!(opened(&applet), std::slice::from_ref(&warning));
    let page = page_of(&applet);
    assert_eq!(page.alerts.cards[0].button, popup::HIDE_STATEMENT);
    assert_eq!(
        page.alerts.cards[1].button,
        popup::show_statement(applet.refresh.alerts().unwrap().source)
    );
    press(&mut applet, &last);
    assert_eq!(opened(&applet), [warning.clone(), last.clone()]);

    set_wall(fetched.plus(30));
    applet.send(Message::Tick);
    assert_eq!(opened(&applet), [warning.clone(), last.clone()]);
    applet
        .refresh
        .hold_alerts(Some(ocean_shores(fetched.plus(600))), None);
    applet.send(Message::Tick);
    assert_eq!(opened(&applet), [warning.clone(), last.clone()]);

    // The Coastal Flood Warning ends at 23:00 UTC.
    set_wall(at("2026-11-24T23:00:30Z"));
    applet.send(Message::Tick);
    let ids: Vec<String> = rows(&applet).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), 4);
    assert!(!ids.contains(&warning));
    assert_eq!(opened(&applet), std::slice::from_ref(&last));
    assert_eq!(applet.popup.opening().unwrap().cards.state(&warning), None);

    let dallas = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    applet.refresh.hold_alerts(Some(dallas), None);
    applet.send(Message::Tick);
    assert!(opened(&applet).is_empty());
    applet
        .refresh
        .hold_alerts(Some(ocean_shores(fetched.plus(600))), None);
    applet.send(Message::Tick);
    assert!(rows(&applet).iter().any(|(id, _)| *id == last));
    assert!(opened(&applet).is_empty());

    press(&mut applet, &last);
    assert_eq!(opened(&applet), std::slice::from_ref(&last));
    press(&mut applet, &last);
    assert!(opened(&applet).is_empty());
    press(&mut applet, &last);
    assert_eq!(applet.popup.surface(), Some(open), "the popup was reopened");

    applet.send(Message::Pressed(button()));
    assert_eq!(applet.popup, Popup::Closed);
    applet.send(Message::Pressed(button()));
    assert!(rows(&applet).iter().all(|(_, expanded)| !expanded));
    assert_eq!(rows(&applet).len(), 4);
}

/// A wall clock that moves one second on at each reading, so that two
/// readings of it never give the same moment.
fn ticking_wall() -> Time {
    let now = test_wall();
    set_wall(now.plus(1));
    now
}

// The open popup shows the alerts of Ocean Shores, and the wall clock
// moves one second at each reading. A tick comes at each second from a
// little after the end of the Coastal Flood Warning back to well
// before it, so that in some run the end falls between any two
// readings of one pass. After every tick the cards that the opening
// holds name exactly the alerts whose cards the page draws, and over
// the runs the warning is both drawn and gone.
#[test]
fn the_cards_and_the_page_after_a_message_are_of_one_moment() {
    let fetched = at("2026-11-24T20:36:49Z");
    let warning_ends = at("2026-11-24T23:00:00Z");
    let list = crate::provider::sample_alerts_v02("alerts/live/ocean-shores-several.json", fetched);
    let every: Vec<String> = list.active(fetched).iter().map(|a| a.id.clone()).collect();
    let mut counts = Vec::new();
    for before in -2..12 {
        let mut applet = idle_applet(Anchor::Top);
        applet.wall = test_wall;
        set_wall(fetched);
        applet.refresh.hold_alerts(Some(list.clone()), None);
        applet.send(Message::Pressed(button()));
        applet.wall = ticking_wall;
        set_wall(warning_ends.plus(-before));
        applet.send(Message::Tick);

        let open = applet.popup.opening().expect("the popup stays open");
        let held: Vec<&String> = every
            .iter()
            .filter(|id| open.cards.state(id).is_some())
            .collect();
        let page = page_of(&applet);
        let drawn: Vec<&String> = page.alerts.cards.iter().map(|card| &card.id).collect();
        assert_eq!(held, drawn, "{before} s before the end");
        counts.push(drawn.len());
    }
    assert!(counts.contains(&every.len()) && counts.contains(&(every.len() - 1)));
}

/// An applet that shows the recorded clear Denver forecast after one
/// round, with the test's wall clock, and the provider that counts its
/// rounds.
pub(super) fn denver_applet() -> (Sundog, Arc<Counting>) {
    applet_with_model(crate::provider::sample_model())
}

/// An applet at the Denver place that shows `model` after one round,
/// with the test's wall clock at the model's moment, and the provider
/// that counts its rounds.
pub(super) fn applet_with_model(model: crate::provider::Forecast) -> (Sundog, Arc<Counting>) {
    let (applet, provider) = applet_after_round(Ok(()), model);
    assert!(applet.refresh.model().is_some());
    assert_eq!(applet.refresh.running_job(), None);
    (applet, provider)
}

/// An applet at the Denver place whose one round ended with `result`,
/// which gives `model` when it is good, with the test's wall clock at
/// the model's moment, and the provider that counts its rounds.
#[track_caller]
fn applet_after_round(
    result: Result<(), crate::provider::ProviderError>,
    model: crate::provider::Forecast,
) -> (Sundog, Arc<Counting>) {
    let now = model.now;
    let provider = Counting::new(vec![result], model);
    let mut applet = new_applet(Refresh::new(provider.clone(), None));
    // The read alerts start as the read at start of an empty store
    // leaves them, so that a change is written.
    applet.refresh.start_viewed(Viewed::default());
    applet.wall = test_wall;
    set_wall(now);
    let place = crate::refresh::tests::denver_settings();
    let round = applet.first_round(place, Clocks::read(), now);
    applet.send(Message::Done(Box::new(round.run_at(now))));
    (applet, provider)
}

// With the Dallas Freeze Warning held at the Denver place, the tooltip
// leaves the read alerts empty, so a glance at the panel silences
// nothing. Opening the popup makes the warning read, kept with the
// place, and hands one write to the store. A press on the line of the
// others, on `Hide full statement`, the event of the warning's opened
// statement, the event of an alert that is not in the list, closing
// the popup and opening it again change nothing more and hand no
// other write.
#[test]
fn opening_the_popup_makes_the_alerts_read_and_nothing_after_it_does() {
    let (mut applet, _) = denver_applet();
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    let id = alerts.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(alerts), None);
    applet.viewed_store = Some(viewed::Store::new(
        crate::testing::scratch("applet-viewed").join("cache"),
    ));
    let before = applet.refresh.viewed_state().clone();

    assert!(!show_tooltip(&mut applet).is_empty());
    assert_eq!(applet.refresh.viewed_state(), &before);
    assert!(applet.refresh.take_viewed_effects().is_empty());

    // `handle` rather than `update`, which would hand the write to the
    // store itself before the test could look.
    let _ = applet.handle(Message::Pressed(button()));
    assert!(applet.refresh.viewed().contains(&id));
    assert_eq!(applet.refresh.viewed().entries()[0].place, "39.74,-104.99");
    let written = applet.refresh.viewed().clone();
    assert_eq!(
        applet.refresh.take_viewed_effects(),
        vec![viewed::Effect::Write(1, written)]
    );

    for message in [
        Message::ShowAllAlerts,
        Message::HideStatement(id.clone()),
        Message::StatementOpened(id.clone()),
        Message::StatementOpened("urn:oid:no-such-alert".to_owned()),
        Message::Pressed(button()),
        Message::Pressed(button()),
    ] {
        let _ = applet.handle(message);
    }
    let _ = applet.view();
    assert_eq!(applet.refresh.viewed().entries().len(), 1);
    assert!(applet.refresh.take_viewed_effects().is_empty());
}

// With no cache folder the applet has no store: opening the popup
// still makes the alert read in memory, but hands no write to the disk.
#[test]
fn with_no_cache_folder_a_read_alert_starts_no_write() {
    let (mut applet, _) = denver_applet();
    let fetched = at("2026-11-24T20:36:49Z");
    set_wall(fetched);
    let alerts = crate::provider::sample_alerts_v02("alerts/live/dallas-one.json", fetched);
    let id = alerts.alerts[0].id.clone();
    applet.refresh.hold_alerts(Some(alerts), None);
    applet.viewed_store = None;

    // `handle` rather than `update`, which would hand the change to the
    // write itself before the test could look.
    let _ = applet.handle(Message::Pressed(button()));
    assert!(applet.refresh.viewed().contains(&id));
    assert!(matches!(
        applet.refresh.viewed_state(),
        viewed::State::Read { change: 1, .. }
    ));
    assert!(applet.write_viewed().is_none());
    assert!(applet.refresh.take_viewed_effects().is_empty());
}

/// An applet at the Denver place whose first round failed on the
/// network, with no forecast to show, and the test's wall clock.
fn failed_applet() -> (Sundog, Arc<Counting>) {
    let network = Err(crate::provider::ProviderError::Network);
    let (applet, provider) = applet_after_round(network, crate::provider::sample_model());
    assert!(applet.refresh.model().is_none());
    assert!(applet.refresh.error().is_some());
    (applet, provider)
}

/// The weather icon that the panel draws now: the one its view gives.
fn drawn_icon(applet: &Sundog) -> view::Icon {
    let _ = applet.view();
    applet.shown_icon.get().expect("the view sets the icon")
}

/// The file that the expected table gives clear current conditions at
/// the time of day, the sun, the phase and the moon of a row of the
/// expected sky table.
fn clear_file(sky: &std::collections::BTreeMap<String, String>) -> String {
    let columns = ["version", "sun_up", "phase", "moon_up"];
    crate::testing::v02::read_tsv("expected/icons/current.tsv")
        .into_iter()
        .find(|row| row["condition"] == "clear" && columns.iter().all(|c| row[*c] == sky[*c]))
        .unwrap_or_else(|| panic!("clear {:?}", columns.map(|c| &sky[c])))["file"]
        .clone()
}

// With the clear Denver forecast at the Denver place, the panel shows
// at each moment of the expected Denver times of day the file of that
// time of day and of the moon seen then: the sun at the horizon in the
// half hours around sunrise and sunset, the day file between them, and
// at night the moon of the moment while it is up, else the night with
// the moon down. The clock moves at each tick and no tick starts a
// round.
#[test]
fn the_panel_shows_the_sun_and_moon_of_the_moment_at_the_place() {
    let (mut applet, provider) = denver_applet();
    let rows: Vec<_> = crate::testing::v02::read_tsv("expected/sky/versions.tsv")
        .into_iter()
        .filter(|row| row["place"] == "denver")
        .collect();
    assert!(rows.len() >= 100);
    let mut seen = std::collections::BTreeSet::new();
    for row in &rows {
        set_wall(at(&row["moment"]));
        applet.send(Message::Tick);
        let expected = clear_file(row);
        let view::Icon::File(file) = drawn_icon(&applet) else {
            panic!("{}: a theme icon", row["moment"]);
        };
        assert_eq!(file, expected, "{} {}", row["moment"], row["version"]);
        seen.insert(row["version"].clone());
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(*provider.rounds.lock().unwrap(), 1);
    assert_eq!(applet.refresh.running_job(), None);
}

// The clear Denver forecast is shown 15 s before the half hour ahead of
// the sunset of November 24 begins, with the day file. The clock moves
// 30 s, past that edge, with no new round: the tick that follows makes
// the panel show the sunset file, and starts no request.
#[test]
fn the_icon_changes_at_the_next_tick_across_the_edge_of_a_window() {
    let (mut applet, provider) = denver_applet();
    // Sunset at Denver on 2026-11-24 is at 23:39:35Z, so its window
    // begins at 23:09:35Z.
    set_wall(at("2026-11-24T23:09:20Z"));
    applet.send(Message::Tick);
    assert_eq!(drawn_icon(&applet), view::Icon::File("clear-day.svg"));
    set_wall(at("2026-11-24T23:09:50Z"));
    applet.send(Message::Tick);
    assert_eq!(drawn_icon(&applet), view::Icon::File("clear-sunset.svg"));
    assert_eq!(*provider.rounds.lock().unwrap(), 1);
    assert_eq!(applet.refresh.running_job(), None);
}

// The clear Denver forecast at the Denver place, a minute before and a
// minute after each moonrise of the expected moon table that falls in
// the night: before it the panel shows the clear night with the moon
// down and its tooltip says `Clear` alone, and at the tick after it the
// clear night in the phase of the moment, with the tooltip naming that
// moon, all with no new round.
#[test]
fn the_moon_appears_at_the_tick_after_it_rises() {
    crate::i18n::testing::english();
    let (mut applet, provider) = denver_applet();
    let rows: Vec<_> = crate::testing::v02::read_tsv("expected/sky/moon-altitude.tsv")
        .into_iter()
        .filter(|row| row["place"] == "denver")
        .collect();
    let mut rises = 0;
    for pair in rows.windows(2) {
        let (before, after) = (at(&pair[0]["moment"]), at(&pair[1]["moment"]));
        let rising = pair[0]["moon_up"] == "false" && pair[1]["moon_up"] == "true";
        let dark =
            |t| crate::sky::sun(t, 39.74, -104.99).time_of_day == crate::sky::TimeOfDay::Night;
        if !(rising && after.seconds_since(before) == 120 && dark(before) && dark(after)) {
            continue;
        }
        set_wall(before);
        applet.send(Message::Tick);
        assert_eq!(
            drawn_icon(&applet),
            view::Icon::File("clear-night-moondown.svg"),
            "{}",
            pair[0]["moment"]
        );
        let dark_sky = applet.shown_tooltip.borrow().clone();
        assert!(dark_sky.contains("\nClear\n"), "{dark_sky}");
        set_wall(after);
        applet.send(Message::Tick);
        let phase = crate::sky::phase_seen(after, 39.74).name();
        let view::Icon::File(file) = drawn_icon(&applet) else {
            panic!("a theme icon");
        };
        assert_eq!(
            file,
            format!("clear-night-{phase}.svg"),
            "{}",
            pair[1]["moment"]
        );
        let moonlit = applet.shown_tooltip.borrow().clone();
        let words = format!("\nClear, {} moon\n", phase.replace('-', " "));
        assert!(moonlit.contains(&words), "{moonlit}");
        rises += 1;
    }
    assert!(rises > 0, "no moonrise at night in the table");
    assert_eq!(*provider.rounds.lock().unwrap(), 1);
    assert_eq!(applet.refresh.running_job(), None);
}

/// What the panel and the forecast page of `applet` show at `now`: the
/// panel's icon, text and last tooltip line, and of the page the place
/// line, the card's text, the warning line and whether the current
/// conditions show.
type ForecastViews = (
    view::Icon,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    bool,
);

fn forecast_views(applet: &Sundog, now: Time) -> ForecastViews {
    let panel = applet.panel_view(now);
    let page = applet.forecast_view();
    (
        panel.icon,
        panel.text,
        panel.tooltip.last().cloned().unwrap_or_default(),
        page.header.place,
        page.message,
        page.header.warning,
        page.current.is_some(),
    )
}

// The panel and the forecast page read the one state of the forecast
// data, which the applet hands to both. Over a provider whose first
// round fails, whose second answers and whose third fails again, the
// applet goes through each state by the refresh itself: before the
// settings are read, with no place, waiting for the first round, after
// that round failed, with the forecast, and with the forecast beside
// the error of the last round. The page shows the error's message in
// its card while no forecast is held, and in its warning line beside a
// forecast, as the panel shows it in its tooltip.
#[test]
fn each_state_of_the_forecast_has_its_panel_and_its_page() {
    crate::i18n::testing::english();
    use crate::provider::ProviderError;
    use crate::refresh::tests::at;
    let model = crate::provider::sample_model();
    let results = vec![
        Err(ProviderError::Network),
        Ok(()),
        Err(ProviderError::Network),
    ];
    let provider = Counting::new(results, model.clone());
    let mut applet = new_applet(Refresh::new(provider, None));
    applet.wall = test_wall;
    let now = model.now;
    set_wall(now);
    let message = view::error_message(&ProviderError::Network);
    let unknown = view::Icon::File("unknown.svg");
    let warning = view::Icon::Theme(view::ERROR_ICON);
    let bare = |icon, line: &str, place: &str, card: &str| {
        let card = Some(card.to_owned());
        let (line, place) = (line.to_owned(), place.to_owned());
        (icon, "--°F".to_owned(), line, place, card, None, false)
    };
    let choose = "Choose a place in the settings";
    let waiting = "Waiting for the forecast";
    let place = "39.74,-104.99";

    let views = forecast_views(&applet, now);
    assert_eq!(
        views,
        bare(unknown, waiting, "No place set", choose),
        "not started"
    );

    let job = applet.refresh.settings_changed(Settings::default(), at(0));
    assert!(job.is_none());
    let views = forecast_views(&applet, now);
    assert_eq!(
        views,
        bare(unknown, "No place set", "No place set", choose),
        "no place"
    );

    let settings = crate::refresh::tests::denver_settings();
    // A place after a reading with none is a change of place: its round
    // starts at once.
    let round = applet.refresh.settings_changed(settings, at(1)).unwrap();
    assert_eq!(
        forecast_views(&applet, now),
        bare(unknown, waiting, place, waiting)
    );

    assert!(applet.refresh.finished(round.run_at(now), at(1)).is_none());
    let views = forecast_views(&applet, now);
    assert_eq!(views, bare(warning, &message, place, &message), "failed");

    let due = applet.refresh.due(at(1)).expect("a round after the wait");
    let round = applet.refresh.poll(at(due.as_secs())).unwrap();
    assert!(
        applet
            .refresh
            .finished(round.run_at(now), at(due.as_secs()))
            .is_none()
    );
    let (icon, text, line, shown_place, card, warning_line, current) = forecast_views(&applet, now);
    assert_ne!(icon, warning, "shown");
    assert_eq!(text, "28°F");
    assert_eq!(line, "Updated just now");
    // With a forecast the place line names the town of the forecast.
    let town = model.nearby.clone().expect("the town of the sample");
    assert_eq!(shown_place, town);
    assert_eq!((card, warning_line, current), (None, None, true), "shown");

    let due = applet
        .refresh
        .due(at(due.as_secs()))
        .expect("the next round");
    let round = applet.refresh.poll(at(due.as_secs())).unwrap();
    assert!(
        applet
            .refresh
            .finished(round.run_at(now), at(due.as_secs()))
            .is_none()
    );
    let (_, text, line, shown_place, card, warning_line, current) = forecast_views(&applet, now);
    assert_eq!(shown_place, town);
    assert_eq!(text, "28°F");
    assert_eq!(line, message);
    assert_eq!((card, current), (None, true), "shown with an error");
    let warning_line = warning_line.expect("the warning line of the error");
    assert!(warning_line.starts_with(&message), "{warning_line}");
}

/// How a test makes the work of a background task end.
#[derive(Clone, Copy, PartialEq)]
enum End {
    Normal,
    Panic,
}

impl End {
    /// Panics when the test asks the work to.
    fn work(self) {
        assert!(self == End::Normal, "the test makes this work panic");
    }
}

/// A transport whose request ends as `End` says, and otherwise gets an
/// answer too large to read.
struct Searched(End);

impl crate::http::Transport for Searched {
    fn get(
        &self,
        _url: &str,
        _headers: &[(&str, &str)],
    ) -> Result<crate::http::Response, crate::http::TransportError> {
        self.0.work();
        Err(crate::http::TransportError::TooLarge)
    }
}

/// An applet that has read no settings and runs no round.
fn unstarted_applet() -> Sundog {
    new_applet(Refresh::new(
        Counting::new(vec![Ok(())], crate::provider::sample_model()),
        None,
    ))
}

/// The five tasks that the applet runs off its update, each with the
/// name that its log line gives and the messages it sends when its work
/// ends early, with work that ends as `end` says: the read at start, a
/// place search, a write of the settings, a write of the read alerts
/// and a removal of the cache files.
fn background_tasks(end: End) -> Vec<(&'static str, Task<Message>, Vec<Message>)> {
    let mut applet = unstarted_applet();
    let read = Settings {
        refresh_minutes: 30,
        ..Settings::default()
    };
    let search = SearchJob {
        id: 7,
        text: "Denver".to_owned(),
        geocoder: geocoder::recorded(Box::new(Searched(end))),
    };
    let no_answer = Message::Found(7, "Denver".to_owned(), Err(geocoder::SearchError::Network));
    let (_, ticket) = applet.new_write();
    let failed = Message::WriteEnded {
        number: ticket,
        landed: false,
    };
    vec![
        (
            "settings read",
            start_read(move || {
                end.work();
                (read, Viewed::default())
            }),
            vec![Message::StartFailed(Settings::default())],
        ),
        ("place search", search.task(), vec![no_answer]),
        (
            "settings write",
            applet.write(ticket, move |_| {
                end.work();
                true
            }),
            vec![failed],
        ),
        (
            "viewed alerts write",
            viewed_write(move || end.work()),
            vec![],
        ),
        (
            "cache files removal",
            cache_removal(move || end.work()),
            vec![],
        ),
    ]
}

/// The messages in the form that a test compares, since a message has
/// no equality of its own.
fn texts(messages: impl IntoIterator<Item = Message>) -> Vec<String> {
    messages
        .into_iter()
        .map(|message| format!("{message:?}"))
        .collect()
}

/// Runs `task` as `run_task` does, but hands its blocking work to a
/// runtime that has already shut down, so that none of that work runs.
fn run_task_after_shutdown(task: Task<Message>) -> Vec<Message> {
    use cosmic::iced::futures::StreamExt;

    let Some(stream) = cosmic::iced::runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let gone = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let handle = gone.handle().clone();
    drop(gone);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async move {
        let _gone = handle.enter();
        stream
            .filter_map(|action| async move {
                match action {
                    cosmic::iced::runtime::Action::Output(cosmic::Action::App(message)) => {
                        Some(message)
                    }
                    _ => None,
                }
            })
            .collect()
            .await
    })
}

// Each background task whose work panics logs exactly one line with its
// own name, and sends what the applet does without the work: the
// default settings, a search with no answer, a write that failed, or
// nothing.
#[test]
fn a_background_task_whose_work_panics_logs_its_name() {
    for (name, task, early) in background_tasks(End::Panic) {
        let _ = crate::take_logged();
        let sent = run_task(task).into_iter().map(|(_, message)| message);
        assert_eq!(texts(sent), texts(early), "{name}");
        assert_eq!(crate::take_logged(), [format!("{name} ended early")]);
    }
}

// Each background task whose runtime has shut down before its work
// could run logs exactly one line with its own name, and sends the
// same as when the work panics.
#[test]
fn a_background_task_on_a_shut_down_runtime_logs_its_name() {
    for (name, task, early) in background_tasks(End::Normal) {
        let _ = crate::take_logged();
        assert_eq!(texts(run_task_after_shutdown(task)), texts(early), "{name}");
        assert_eq!(crate::take_logged(), [format!("{name} ended early")]);
    }
}

// Each background task whose work ends normally logs no line of an
// early end, and a task that sends a message sends its work's own.
#[test]
fn a_background_task_that_ends_normally_logs_no_early_end() {
    for (name, task, early) in background_tasks(End::Normal) {
        let _ = crate::take_logged();
        let sent = texts(run_task(task).into_iter().map(|(_, message)| message));
        if !early.is_empty() {
            assert_eq!(sent.len(), 1, "{name}");
            assert_ne!(sent, texts(early), "{name}");
        }
        let logged = crate::take_logged();
        assert!(
            !logged.iter().any(|line| line.ends_with("ended early")),
            "{name}: {logged:?}"
        );
    }
}

// A write of the settings whose work panics ends as a write that
// failed: handed to the applet, it starts no new write, and the
// forecast page shows no message for it.
#[test]
fn a_settings_write_that_ended_early_is_not_tried_again() {
    let mut applet = unstarted_applet();
    let shown = applet.forecast_view().message;
    let (_, ticket) = applet.new_write();
    let sent = run_task(applet.write(ticket, |_| {
        End::Panic.work();
        true
    }));
    let [(_, ended @ Message::WriteEnded { landed: false, .. })] = sent.as_slice() else {
        panic!("one failed write, not {sent:?}");
    };
    let after = run_task(applet.update(ended.clone()));
    assert!(
        !after
            .iter()
            .any(|(_, message)| matches!(message, Message::WriteEnded { .. })),
        "{after:?}"
    );
    assert_eq!(applet.forecast_view().message, shown);
}
