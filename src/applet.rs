//! The panel button: the libcosmic application that the panel embeds.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use cosmic::app::{Core, Task};
use cosmic::iced::event::{self, PlatformSpecific, wayland};
use cosmic::iced::keyboard::{self, key::Named};
use cosmic::iced::runtime::platform_specific::wayland::popup::SctkPopupSettings;
use cosmic::iced::{Color, Event, Length, Limits, Rectangle, Size, Subscription, window};
use cosmic::widget::wayland::tooltip::widget::Tooltip;
use cosmic::widget::{self, autosize};
use cosmic::{Element, theme};

use crate::about;
use crate::config::{
    AlertIcon, AlertMark, ClockSetting, DecimalMarkSetting, Folder, Key, KeyWrite, PlacesWrite,
    Settings, UnitSetting, WriteOrder,
};
use crate::disk_cache;
use crate::geocoder::{self, Geocoder};
use crate::links;
use crate::panel::PanelInputs;
#[cfg(test)]
use crate::panel::{Anchor, Metrics};
use crate::places;
use crate::popup::{self, BodyScroll, ForecastView, Page, Scrolls, StripScroll};
#[cfg(test)]
use crate::popup::{Selection, SelectionEvent};
use crate::provider::alerts::Level;
use crate::refresh::{Done, Job, Refresh};
use crate::schedule::{Clocks, TICK, WakeEvent, WakeUp};
use crate::settings::{self as page, SettingsPage, SettingsView};
use crate::system::{PANEL_CLOCK_ID, PanelClock, System};
use crate::texts;
use crate::time::Time;
use crate::view::{self, Frames};
use crate::viewed::{self, Viewed};
use crate::window as applet_window;
#[cfg(test)]
use crate::window::Layout;

/// What an action on My places writes, with the job of the round of the
/// new place when the place changed.
type Applied = (PlacesWrite, Option<Job>);

/// The application ID. libcosmic uses it as the window's app ID, which is
/// how the panel and the compositor know the window, and the applet uses
/// it as the name of its settings and cache folders. The About page names
/// it in the details it copies, so a bug report names this same app.
pub const APP_ID: &str = "io.github.elalonde.sundog";

/// How long the pointer rests on the button before the tooltip shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(100);

/// The ID of the widget that sizes the window to the button. libcosmic
/// tracks the window's size under this ID between layouts.
static AUTOSIZE_ID: LazyLock<widget::Id> = LazyLock::new(|| widget::Id::new("sundog-autosize"));

/// The tooltip's popup window. There is at most one tooltip at a time.
static TOOLTIP_WINDOW: LazyLock<window::Id> = LazyLock::new(window::Id::unique);

/// The ID of the widget that sizes the forecast popup to its content.
static POPUP_AUTOSIZE_ID: LazyLock<widget::Id> =
    LazyLock::new(|| widget::Id::new("sundog-popup-autosize"));

/// The space between the popup's frame and its content, in logical pixels,
/// the same on every side.
const POPUP_PADDING: f32 = spacing::SPACE_S;

/// What the applet learns at start, outside the toolkit.
pub struct Start {
    pub panel: PanelInputs,
    /// The page that the start option, the `SUNDOG_OPEN` variable
    /// (`popup::OPEN_VARIABLE`), opens once the panel window is shown.
    pub open: Option<Page>,
    /// The name of the system's time zone, when it is known.
    pub system_zone: Option<String>,
    /// The unit and the decimal mark of the session's locale.
    pub system: System,
}

/// How long the watch of the settings waits with no further change before
/// it applies what it read. A transaction writes its keys one file at a
/// time, and an editor may save them one by one; applied at once, each key
/// would make a place that was never set, and a change of place starts a
/// round.
const WATCH_QUIET: Duration = Duration::from_millis(300);

/// One place search, to run off the applet's update.
struct SearchJob {
    id: u64,
    text: String,
    geocoder: Arc<dyn Geocoder>,
}

impl SearchJob {
    /// Sends the search and waits for its answer.
    fn run(self) -> Message {
        let outcome = self.geocoder.search(&self.text);
        Message::Found(self.id, self.text, outcome)
    }

    /// Runs the search off the update. A search that ended early ends as
    /// one that got no answer, so that the page does not show `Searching…`
    /// for ever.
    fn task(self) -> Task<Message> {
        let (id, text) = (self.id, self.text.clone());
        cosmic::task::future(async move {
            off_update("place search", move || self.run())
                .await
                .unwrap_or(Message::Found(
                    id,
                    text,
                    Err(geocoder::SearchError::Network),
                ))
        })
    }
}

/// What the build says about itself on the About page.
#[derive(Clone, Copy, Debug)]
struct Build {
    version: &'static str,
    package: Option<&'static str>,
}

impl Build {
    /// This binary's version, fixed when it was built, and the package value
    /// that its mark holds, which a packer may have changed since.
    fn this() -> Build {
        Build {
            version: env!("CARGO_PKG_VERSION"),
            package: crate::package::value(),
        }
    }
}

/// The class of the panel button: libcosmic's style for a button in the
/// panel, which shows its hover and press states the way the panel's own
/// applets do.
pub fn button_class() -> theme::Button {
    theme::Button::AppletIcon
}

pub struct Sundog {
    core: Core,
    panel: PanelInputs,
    /// The largest size that the panel suggests for the window, once it has
    /// sent one.
    bound: Option<Size>,
    /// The forecast and the state of its refresh.
    refresh: Refresh,
    /// The wake-up for the time at which the refresh says that the next
    /// round is due, so that each due round gets one wake-up, not one per
    /// message, and a due time that a poll could not start wakes nothing.
    wake: WakeUp,
    /// The boot and monotonic clocks that the refresh and the wake-up read;
    /// the tests set clocks of their own, to put a due time in the past.
    clocks: fn() -> Clocks,
    /// The popup, with what lives for one opening of it. There is at most
    /// one.
    popup: Popup,
    /// The tooltip of the panel button, which never shows over the popup.
    hint: Hint,
    /// The wall clock that the panel and the forecast page are computed at;
    /// the tests set a clock of their own to move time past the end of an
    /// hour or across a sunrise.
    wall: fn() -> Time,
    /// The same wall clock in milliseconds, which only the blink of the
    /// alert mark reads. The tests read it from their own clock, which
    /// they move to either side of the change of a frame.
    wall_millis: fn() -> i64,
    /// The weather icon that the panel showed last, so that the log tells
    /// of each change once.
    shown_icon: std::cell::Cell<Option<view::Icon>>,
    /// The panel button's rectangle in the window, as last seen, which the
    /// popup is placed against.
    button: Rectangle,
    /// The name of the system's time zone, read once at start.
    system_zone: Option<String>,
    /// The place search that the settings page uses.
    geocoder: Arc<dyn Geocoder>,
    /// The number of the last search sent, which tells its answer from
    /// those of earlier searches.
    last_search: u64,
    /// When the last search of this run was answered, and its error when it
    /// failed. The About page tells from it what the search is doing; it
    /// outlives the popup, unlike the settings page's own state.
    search_answer: Option<(Time, Option<geocoder::SearchError>)>,
    /// The version and the package value of the build, which the About
    /// page shows. A test sets other values to show the page of another
    /// build.
    build: Build,
    /// How a link of the About page is opened.
    opener: links::Opener,
    /// Where every write of the settings goes: the list of places, a key
    /// chosen on the settings page, and the restore of the defaults.
    config_folder: Folder,
    /// Keeps the writes of the settings, each on a thread of its own, in
    /// the order they were asked for.
    write_order: WriteOrder,
    /// When a reading of the watch of the settings is applied, and which of
    /// its keys: none before the read at start, and none that the applet
    /// wrote itself since the last reading applied.
    watch: Watch,
    /// The coordinates of the current place as the last update left them,
    /// so that the next update sees a change of place, whichever message
    /// made it.
    shown_place: Option<String>,
    /// The scrolls that a change of the pressed day or of the selected hour
    /// asked for during the message being handled. They run once the page
    /// is computed again after it, since the strip of a newly pressed day
    /// opens at a column of the new page.
    scrolls: Vec<Scrolls>,
    /// Where the alerts that the user has read are kept across a restart;
    /// none with no cache folder, and then they live in memory only.
    viewed_store: Option<viewed::Store>,
    /// The cycle of the blink of the alert mark.
    blink: BlinkCycle,
    /// The badged frame of the icon as last made, so that it is made again
    /// only when its file, its level or the panel's colour changes, not at
    /// each blink.
    badged: std::cell::RefCell<Option<Badged>>,
    /// The frame that the button showed last, so that a test can tell.
    #[cfg(test)]
    shown_frame: std::cell::Cell<Option<Frame>>,
    /// The picture that the button drew last in place of the weather icon,
    /// none for the plain icon, so that a test can read its bytes.
    #[cfg(test)]
    shown_marked: std::cell::RefCell<Option<widget::icon::Handle>>,
    /// The tooltip text of the last view, so that a test can tell.
    #[cfg(test)]
    shown_tooltip: std::cell::RefCell<String>,
    /// How many times the badged frame was made, so that a test can tell
    /// that a blink reuses the kept one.
    #[cfg(test)]
    badged_made: std::cell::Cell<u32>,
    /// The large "!" of each colour that has shown, made once and kept,
    /// so that a blink does not make it again at each frame.
    large: std::cell::RefCell<Vec<Large>>,
    /// How many times a large "!" was made, so that a test can tell that a
    /// blink reuses the kept one.
    #[cfg(test)]
    large_made: std::cell::Cell<u32>,
}

#[derive(Clone, Debug)]
pub enum Message {
    /// The panel suggested a new largest size for the window.
    Bounds(Option<Size>),
    /// The read at start gave no answer, because the thread that read the
    /// settings failed; it carries the settings to use instead, the
    /// defaults.
    StartFailed(Settings),
    /// The settings and the alerts that the user has read were read at
    /// start, the second before any alert list is held.
    Started(Settings, Viewed),
    /// The watch of the settings read them after a change of their files.
    Watched(Settings),
    /// The quiet time after change `n` that the watch saw has passed.
    Settled(u64),
    /// The write of the settings of this number ended, with its keys in
    /// the files when `landed`.
    WriteEnded { number: u64, landed: bool },
    /// A background job ended. The result holds the whole memory cache, so
    /// it is boxed to keep the other messages small.
    Done(Box<Done>),
    /// The background job of this number ended without a result, which
    /// happens only when the runtime shuts its thread down.
    Lost(u64),
    /// The text of the search field changed.
    SearchInput(String),
    /// Enter in the search field, or its button: send a search.
    Search,
    /// The search of this number, for this text, ended.
    Found(u64, String, geocoder::Outcome),
    /// A result of the list was pressed, by its place in the list: add it
    /// to My places and make it current.
    Choose(usize),
    /// The text of the coordinates field changed.
    CoordinatesInput(String),
    /// Enter in the coordinates field, or its button `Add`: add the typed
    /// place to My places and make it current.
    AddCoordinates,
    /// A row of My places was pressed, by its place in the list and the
    /// place text it was drawn with: make it the current place.
    ChoosePlace(usize, Option<String>),
    /// The delete button of a row of My places was pressed, as for
    /// `ChoosePlace`.
    RemovePlace(usize, Option<String>),
    /// A unit, or the system's, was chosen on the settings page.
    Unit(UnitSetting),
    /// A clock, or the system's, was chosen on the settings page.
    Clock(ClockSetting),
    /// A decimal mark, or the system's, was chosen on the settings page.
    DecimalMark(DecimalMarkSetting),
    /// A refresh interval, in minutes, was chosen on the settings page.
    RefreshMinutes(u32),
    /// How the panel tells of an active alert was chosen on the settings
    /// page.
    AlertMark(AlertMark),
    /// A choice of what the blink of the alert mark shows was pressed on
    /// the settings page. It is sent also while the item is not
    /// available, so the update decides whether it writes anything.
    AlertIcon(AlertIcon),
    /// The switch that lets US places keep the US alerts with another
    /// forecast was turned on or off.
    AlertsWithOtherSources(bool),
    /// The closed source list of a row of My places was pressed, by the
    /// row's place in the list.
    SourcePressed(usize),
    /// A press outside the open source list, which closes it.
    SourceClosed,
    /// An entry of the open source list of a row was pressed: the row's
    /// place in the list, and the identity text of the provider chosen, or
    /// none for the default.
    SetSource(usize, Option<&'static str>),
    /// The source that added places start at was chosen, as for
    /// `SetSource`.
    NewPlaceSource(Option<&'static str>),
    /// `Restore…` of the group `Defaults` was pressed: ask first.
    RestoreAsked,
    /// `Cancel` answered the question: nothing changes.
    RestoreCancelled,
    /// `Restore` answered the question: every setting, the saved places and
    /// what the applet keeps of them go back to how a new install has them.
    Restore,
    /// The line that says the defaults are back has been shown long enough.
    RestoredShown,
    /// The watch of COSMIC's panel clock read the clock its switch
    /// "24-hour time" gives, at start or after a change.
    PanelClock(PanelClock),
    /// The clocks are read once every `TICK`, to see a resume and to update
    /// the age of the data.
    Tick,
    /// The sleep with this number, set for the time of the next round,
    /// ended.
    Wake(u64),
    /// The button was pressed, at this rectangle in the window. A press
    /// opens the popup when it is closed and closes it when it is open.
    Pressed(Rectangle),
    /// The compositor showed a window or a popup for the first time, at
    /// this size.
    Opened(window::Id, Size),
    /// Escape was pressed in a window or popup that has the keyboard.
    Escape(window::Id),
    /// A window or popup was closed, by the applet or by the compositor.
    Closed(window::Id),
    /// A button of the popup asks for one of its pages.
    Show(Page),
    /// The alert card with this ID was pressed: anywhere on it while it is
    /// collapsed, which opens its full statement, or on its top line while
    /// it is expanded, which closes it.
    CardPressed(String),
    /// The button `Hide full statement` of the alert card with this ID was
    /// pressed.
    HideStatement(String),
    /// The column of this date in the row of the days was pressed: its
    /// day becomes the pressed day, whose hours the hours card shows, or,
    /// when it already was, the press lets it go.
    DayPressed(crate::time::Date),
    /// `Back to now` was pressed: no day is pressed and no hour selected
    /// any more, and the hours card shows the next 24 hours again.
    BackToNow,
    /// The column of the hours strip that starts at this time was pressed,
    /// with the pointer or with Enter or Space: its hour becomes the
    /// selected hour, whose text opens under the hours card, or, when it
    /// already was, the press closes that text.
    HourPressed(Time),
    /// The body of the forecast page now stands at this offset from the
    /// top of its content, after a scroll by the user or by the applet.
    BodyScrolled(f32),
    /// The strip of the hours now stands at this offset from its left end.
    HoursScrolled(f32),
    /// The line that stands for the alert cards after the second was
    /// pressed: every card is shown until the popup closes.
    ShowAllAlerts,
    /// The mark beside the name of a place that gets no alerts was
    /// pressed, with the pointer or with Enter: its note opens, or stays
    /// open when the focus opened it, and a second press closes it.
    NoAlertsMarkPressed,
    /// The mark beside the name of a place that gets no alerts took the
    /// keyboard focus (true), which opens its note, or lost it, which
    /// closes it.
    NoAlertsMarkFocused(bool),
    /// A press outside the open note of that mark, which closes it.
    NoAlertsNoteClosed,
    /// The user opened the full statement of the alert with this ID. The
    /// press that expands a card sends it, once per press, and it makes the
    /// alert count as read. The popup is open then, and opening it read
    /// every active alert already, so the set does not change; the message
    /// stays because the press is still the moment the user read the
    /// statement itself.
    StatementOpened(String),
    /// A link of the About page was pressed, with its address.
    OpenLink(String),
    /// The opener handed the address on.
    LinkOpened,
    /// The opener failed for the address, with what went wrong.
    LinkFailed(String, String),
    /// `Copy details` was pressed.
    CopyDetails,
    /// The pointer came onto the panel button. The tooltip's widget hands
    /// over the action that opens the tooltip, which the applet keeps until
    /// the pointer has rested there for `TOOLTIP_DELAY`.
    TooltipEntered(cosmic::surface::Action<Message>),
    /// The tooltip's delay with this number ended, with the action that
    /// opens the tooltip.
    TooltipDelayEnded(u64, cosmic::surface::Action<Message>),
    /// The pointer left the panel button.
    TooltipLeft,
    /// One frame of the blinking alert mark has shown for its period. It
    /// only makes a new view, which shows the other frame.
    Blink,
}

/// The badged frame of the icon, kept as one handle, with what it was made
/// from. The toolkit knows an icon by its handle, so a handle kept across
/// views is drawn from the toolkit's cache rather than parsed again.
struct Badged {
    file: &'static str,
    level: Level,
    ring: String,
    handle: widget::icon::Handle,
}

/// The large "!" of one colour, kept as one handle.
struct Large {
    fill: &'static str,
    /// The bytes it was made from, so that a test can tell which.
    #[cfg(test)]
    bytes: &'static [u8],
    handle: widget::icon::Handle,
}

/// The bytes of the badged frame: the icon file `file` with the badge of
/// `level`, ringed in `ring`. The panel and the pictures of the settings
/// page both draw it from here, so the page shows the panel's own frame.
fn badged_bytes(file: &str, level: Level, ring: &str) -> Vec<u8> {
    crate::icons::badged(icon_bytes(file), crate::icons::badge_fill(level), ring)
}

/// The background colour of `theme` as `#RRGGBB`, which rings the badge so
/// that it stands out of the icon as if cut out of it.
fn ring_colour(theme: &cosmic::Theme) -> String {
    let base = theme.cosmic().bg_color();
    crate::icons::hex_colour(base.red, base.green, base.blue)
}

impl cosmic::Application for Sundog {
    type Executor = cosmic::SingleThreadExecutor;
    type Flags = Start;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, start: Self::Flags) -> (Self, Task<Message>) {
        let folder = disk_cache::account_folder();
        if folder.is_none() {
            crate::log("no cache folder: neither XDG_CACHE_HOME nor HOME is an absolute path");
        }
        let refresh = Refresh::with_providers(crate::provider::Providers::real(), folder.clone());
        let (mut applet, resizable) = Self::new(core, start.panel, refresh);
        applet.popup = Popup::Starting(start.open);
        applet.system_zone = start.system_zone;
        applet.refresh.set_system(start.system);
        applet.viewed_store = folder.map(viewed::Store::new);
        // The settings are read once here rather than taken only from the
        // watcher, which sends nothing when it cannot start. The reading
        // is on a thread of its own, like every other use of the disk. The
        // read alerts come with them, whether or not a place is set, so
        // that they are known before the read of the disk cache, which
        // waits for the settings, shows the first alert.
        let store = applet.viewed_store.clone();
        let settings = start_read(move || {
            let viewed = viewed::read_at_start(store.as_ref());
            (crate::config::read_at_start(), viewed)
        });
        (applet, cosmic::task::batch([resizable, settings]))
    }

    // The open popup's forecast page is computed again after every message,
    // not only after the ones known to change it today (the tick, the end
    // of a round, a change of the settings), so that no future message can
    // leave a stale page on the screen. It costs a few dozen short texts.
    fn update(&mut self, message: Message) -> Task<Message> {
        // An alert list held while the popup is open is shown to the user
        // at once, so the refresh reads its active alerts at this moment.
        let open_at = self.popup.opening().is_some().then(|| (self.wall)());
        self.refresh.set_popup_open_at(open_at);
        let mut task = self.handle(message);
        self.refresh.set_popup_open_at(None);
        if let Some(written) = self.write_viewed() {
            task = cosmic::task::batch([task, written]);
        }
        // The applet sees the mark change only at a message, so the cycle of
        // the blink moves here, after each one, and nowhere else.
        let now = (self.wall)();
        let blink_seconds = self.refresh.view_state().alert_mark.blink_seconds();
        let event = match (self.mark_frames(now), blink_seconds) {
            (Some(Frames::Blink), Some(seconds)) => BlinkEvent::Blinks {
                seconds,
                at: (self.wall_millis)(),
            },
            _ => BlinkEvent::DoesNotBlink,
        };
        self.blink = self.blink.step(event);
        let place = self.refresh.place().map(|place| place.text.clone());
        if place != self.shown_place {
            self.shown_place = place;
            task = cosmic::task::batch([
                task,
                self.step_popup(PopupEvent::Part(PartEvent::PlaceChanged)),
            ]);
        }
        // The alert cards follow the list first, so that the page never
        // shows a card in a state that the new list has changed. The list
        // and the page are both taken at the moment read above: an alert
        // that ended between two readings would leave the cards holding a
        // card that the page no longer draws, and a press on it would be
        // lost until the next message.
        if self.popup.opening().is_some() {
            let ids = self.listed_alerts(now);
            let mut effects = self
                .popup
                .step(PopupEvent::Part(PartEvent::AlertsListed(ids)));
            let page = Box::new(self.forecast_view_at(now));
            effects.extend(
                self.popup
                    .step(PopupEvent::Part(PartEvent::PageComputed(page))),
            );
            if effects.contains(&PopupEffect::ComputeAgain) {
                let page = Box::new(self.forecast_view_at(now));
                effects.extend(
                    self.popup
                        .step(PopupEvent::Part(PartEvent::PageComputed(page))),
                );
            }
            task = cosmic::task::batch([task, self.run_popup_effects(effects)]);
        }
        // The scrolls run in the order of the events that asked for them,
        // each read from the page as it now stands.
        let scrolls = std::mem::take(&mut self.scrolls);
        if let Some(open) = self.popup.opening()
            && let Some(page) = &open.forecast
        {
            let mut moves = vec![task];
            // Measured only for a scroll of the strip, since it lays out
            // every text that a column can show.
            let column = || forecast::hour_column_width(page);
            for scroll in scrolls {
                moves.extend(scroll.strip.map(|strip| match strip {
                    StripScroll::ToDay => hours::scroll_hours_to(page.hours_open_at, column()),
                    StripScroll::ToLeftEnd => hours::scroll_hours_to(0, column()),
                }));
                moves.extend(scroll.body.map(|body| match body {
                    BodyScroll::TextIntoView => body_scroll::bring_text_into_view(),
                    BodyScroll::HourIntoView => body_scroll::bring_hour_into_view(),
                    BodyScroll::ToKeptOffset => body_scroll::scroll_body_to(open.body_offset),
                }));
            }
            task = cosmic::task::batch(moves);
        }
        task
    }

    // libcosmic asks this for every window it closes, the popup among them,
    // also when the compositor ended it after a click outside it.
    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        Some(Message::Closed(id))
    }

    fn view_window(&self, id: window::Id) -> Element<'_, Message> {
        match self.popup.opening().filter(|open| open.id == id) {
            Some(open) => self.popup_view(open.page),
            None => widget::text::body("").into(),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            event::listen_with(window_events),
            self.core
                .watch_config::<Settings>(APP_ID)
                .map(|update| Message::Watched(update.config)),
            // The panel clock's settings are read where cosmic-config keeps
            // them and watched, so that a change of its switch "24-hour
            // time" applies at once. With no such settings the watch gives
            // nothing and the 12-hour clock stays.
            cosmic::cosmic_config::config_subscription::<_, PanelClock>(
                std::any::TypeId::of::<PanelClock>(),
                PANEL_CLOCK_ID.into(),
                <PanelClock as cosmic::cosmic_config::CosmicConfigEntry>::VERSION,
            )
            .map(|update| Message::PanelClock(update.config)),
            cosmic::iced::time::every(TICK).map(|_| Message::Tick),
        ];
        if let Some(seconds) = self.blink.timer() {
            subscriptions.push(blink_timer(seconds));
        }
        // The line after a restore has a timer only while it is shown; its
        // first tick ends it, and leaving the page or closing the popup
        // ends it earlier, along with the timer.
        if self
            .popup
            .opening()
            .is_some_and(|open| open.settings.restore() == page::Restore::Done)
        {
            subscriptions.push(
                cosmic::iced::time::every(page::RESTORED_FOR).map(|_| Message::RestoredShown),
            );
        }
        Subscription::batch(subscriptions)
    }

    fn view(&self) -> Element<'_, Message> {
        let anchor = self.panel.anchor;
        let metrics = self.panel.size.metrics();
        // The age and the icon's time of day are worked out again at each
        // view; the tick once every `TICK` makes a view even while no round
        // ends.
        let now = (self.wall)();
        let shown = self.panel_view(now);
        // One line each time the weather icon changes, since the log is the
        // only way to see which icon a headless panel shows.
        if self.shown_icon.replace(Some(shown.icon)) != Some(shown.icon) {
            crate::log(&format!("panel icon: {}", shown.icon.describe()));
        }
        let frames = shown.mark.as_ref().map(|mark| mark.frames);
        let icon = shown
            .mark
            .as_ref()
            .map_or(AlertIcon::default(), |mark| mark.alert_icon);
        let frame = self.blink.frame(frames, icon, (self.wall_millis)());
        #[cfg(test)]
        self.shown_frame.set(Some(frame));
        // Both marked frames are drawn from a handle at the size of a
        // weather file, so the button keeps its size as the frames change.
        let marked = match (frame, &shown.mark) {
            (Frame::Badged, Some(mark)) => Some(self.badged_handle(
                view::badged_file(shown.icon),
                mark.level,
                ring_colour(&cosmic::theme::active()),
            )),
            (Frame::Large, Some(mark)) => Some(self.large_handle(mark.level)),
            _ => None,
        };
        #[cfg(test)]
        self.shown_marked.replace(marked.clone());
        let button = panel_button(anchor, metrics, &shown, marked);

        let parent = main_window(&self.core);
        // The lines are one text, so that the tooltip reads as one block
        // and is sized by the text itself, the same in the panel and the
        // dock.
        let text = shown.tooltip.join("\n");
        #[cfg(test)]
        self.shown_tooltip.replace(text.clone());
        // The widget has no delay of its own: it tells when the pointer
        // comes and goes, and `Hint` decides when the tooltip shows, also
        // that it never shows while the popup is open.
        let tooltip = Tooltip::new(
            button,
            Some(move |button: Rectangle| {
                applet_window::tooltip_settings(anchor, parent, *TOOLTIP_WINDOW, button)
            }),
            move || {
                Element::from(autosize::autosize(
                    widget::layer_container(widget::text(text.clone()))
                        .layer(cosmic::cosmic_theme::Layer::Background)
                        .padding(spacing::SPACE_XXXS),
                    widget::Id::new("sundog-tooltip"),
                ))
            },
            Message::TooltipLeft,
            Message::TooltipEntered,
        );

        autosize::autosize(tooltip, AUTOSIZE_ID.clone())
            .limits(self.window_limits())
            .into()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(applet_window::style())
    }
}

impl Sundog {
    /// The applet with the refresh it shows, which the tests give a
    /// provider of their own.
    fn new(mut core: Core, panel: PanelInputs, refresh: Refresh) -> (Self, Task<Message>) {
        applet_window::make_applet_core(&mut core);
        // The resize band of zero width in the start settings keeps presses
        // on the button's edges from becoming resize requests, but iced
        // still marks the window resizable, and a compositor could then let
        // the user drag the panel button larger. So the window is told
        // that it is not resizable as well.
        let main = main_window(&core);
        let resizable = applet_window::window_settings(&panel).resizable;
        let task = window::set_resizable(main, resizable);
        let applet = Self {
            core,
            panel,
            bound: None,
            refresh,
            wake: WakeUp::default(),
            clocks: Clocks::read,
            popup: Popup::Starting(None),
            hint: Hint::default(),
            button: Rectangle::default(),
            system_zone: None,
            wall: Time::now,
            #[cfg(not(test))]
            wall_millis: crate::time::now_millis,
            // Every test applet reads the blink from the clock that the
            // tests move, also one that sets a wall clock of its own.
            #[cfg(test)]
            wall_millis: tests::test_wall_millis,
            shown_icon: std::cell::Cell::new(None),
            geocoder: geocoder::geocoder(),
            last_search: 0,
            search_answer: None,
            build: Build::this(),
            #[cfg(not(test))]
            opener: links::through_portal,
            // A test never opens a real link: one that wants a press to
            // reach an opener sets one of its own.
            #[cfg(test)]
            opener: tests::refusing_opener,
            #[cfg(not(test))]
            config_folder: Folder::Account,
            // A test that runs a write lands it in a folder of its own,
            // never in the settings of the account that runs the tests.
            #[cfg(test)]
            config_folder: tests::scratch_folder(),
            write_order: WriteOrder::default(),
            watch: Watch::default(),
            shown_place: None,
            scrolls: Vec::new(),
            viewed_store: None,
            blink: BlinkCycle::Off,
            badged: std::cell::RefCell::new(None),
            #[cfg(test)]
            shown_frame: std::cell::Cell::new(None),
            #[cfg(test)]
            shown_marked: std::cell::RefCell::new(None),
            #[cfg(test)]
            shown_tooltip: std::cell::RefCell::new(String::new()),
            #[cfg(test)]
            badged_made: std::cell::Cell::new(0),
            large: std::cell::RefCell::new(Vec::new()),
            #[cfg(test)]
            large_made: std::cell::Cell::new(0),
        };
        (applet, task)
    }

    // Every arm changes memory only and returns at once: the disk and the
    // network are reached only by the jobs that `after` starts on other
    // threads, so the panel answers while a request hangs.
    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::StartFailed(settings) => {
                // The read at start gave no answer, so the read alerts start
                // from an empty set, as with a file that cannot be used; a
                // read alert is kept from then on and written at its change.
                self.refresh.start_viewed(Viewed::default());
                return self.watch_step(WatchEvent::Start(settings));
            }
            Message::Started(settings, viewed) => {
                self.refresh.start_viewed(viewed);
                return self.watch_step(WatchEvent::Start(settings));
            }
            Message::Watched(settings) => {
                return self.watch_step(WatchEvent::Reading(settings));
            }
            Message::Settled(number) => {
                return self.watch_step(WatchEvent::QuietTime(number));
            }
            Message::WriteEnded { number, landed } => {
                let ended = if landed {
                    WatchEvent::Done(number)
                } else {
                    WatchEvent::Failed(number)
                };
                return self.watch_step(ended);
            }
            Message::SearchInput(text) => {
                self.settings_act(page::PageEvent::Typed(page::Field::Search, text));
            }
            Message::CoordinatesInput(text) => {
                self.settings_act(page::PageEvent::Typed(page::Field::Coordinates, text));
            }
            Message::Search => {
                if let Some(search) = self.search() {
                    return search.task();
                }
            }
            Message::Found(id, text, outcome) => {
                // Only the answer of the last search sent tells what the
                // search does now; an earlier one that arrives late is
                // older news.
                if id == self.last_search {
                    self.search_answer = Some(((self.wall)(), outcome.as_ref().err().cloned()));
                }
                let answered = page::PageEvent::SearchAnswered(id, text, outcome);
                return self.step_popup(PopupEvent::Part(PartEvent::Settings(answered)));
            }
            Message::Choose(index) => {
                let applied = self.add_result(index);
                return self.write_places(applied);
            }
            Message::AddCoordinates => {
                let applied = self.add_coordinates();
                return self.write_places(applied);
            }
            Message::ChoosePlace(index, drawn) => {
                let applied = self.choose_place(index, drawn);
                return self.write_places(applied);
            }
            Message::RemovePlace(index, drawn) => {
                let applied = self.remove_place(index, drawn);
                return self.write_places(applied);
            }
            Message::Unit(unit) => return self.choose_key(KeyWrite::Unit(unit)),
            Message::Clock(clock) => return self.choose_key(KeyWrite::Clock(clock)),
            Message::DecimalMark(mark) => return self.choose_key(KeyWrite::DecimalMark(mark)),
            Message::RefreshMinutes(minutes) => {
                return self.choose_key(KeyWrite::RefreshMinutes(minutes));
            }
            // The list of the alert mark does not open while it is greyed,
            // so a choice that comes then was made just before, and is
            // dropped as a press on the greyed item would be.
            Message::AlertMark(mark) => {
                if !self.settings_view().alert_mark_item.enabled {
                    return Task::none();
                }
                return self.choose_key(KeyWrite::AlertMark(mark));
            }
            // The choices send their value at every press, so a press on
            // a greyed item writes nothing here.
            Message::AlertIcon(icon) => {
                return match self.settings_view().alert_icon.press(icon) {
                    Some(icon) => self.choose_key(KeyWrite::AlertIcon(icon)),
                    None => Task::none(),
                };
            }
            Message::AlertsWithOtherSources(on) => {
                return self.choose_key(KeyWrite::AlertsWithOtherSources(on));
            }
            Message::SourcePressed(index) => {
                let list = places::my_places(&self.held_settings());
                let entry = list.get(index).cloned();
                self.settings_act(page::PageEvent::ListPressed(index, entry));
            }
            Message::SourceClosed => {
                self.settings_act(page::PageEvent::ListDismissed);
            }
            Message::SetSource(index, source) => {
                let applied = self.set_source(index, source);
                return self.write_places(applied);
            }
            Message::NewPlaceSource(source) => {
                // The source already chosen gives no key to write, and its
                // press is no action on the page, as for the other lists.
                let outcome = self.places_outcome(places::Action::SetNewPlaceSource(source));
                if let places::Outcome::Key(write) = outcome
                    && self.chosen()
                {
                    return self.write_key(write);
                }
            }
            // The row of `Defaults` is drawn on the settings page alone, and
            // each of its buttons counts only in the state that draws it.
            Message::RestoreAsked => {
                self.settings_act(page::PageEvent::RestoreAsked);
            }
            Message::RestoreCancelled => {
                self.settings_act(page::PageEvent::RestoreCancelled);
            }
            // The page asks for the restore only while its question is
            // shown, so a second press resets nothing.
            Message::Restore => {
                if self
                    .settings_act(page::PageEvent::RestoreConfirmed)
                    .contains(&page::PageEffect::Restore)
                {
                    return self.restore_defaults();
                }
            }
            Message::RestoredShown => {
                let shown = page::PageEvent::LineShown;
                return self.step_popup(PopupEvent::Part(PartEvent::Settings(shown)));
            }
            Message::PanelClock(PanelClock(clock)) => {
                let system = System {
                    clock,
                    ..*self.refresh.system()
                };
                self.refresh.set_system(system);
            }
            Message::Done(done) => {
                let from_disk = done.is_load();
                let job = self.refresh.finished(*done, (self.clocks)());
                // An answer of a place's area changes the list, which is
                // written as any change of it; the refresh has applied it.
                let areas: Vec<Task<Message>> = self
                    .refresh
                    .take_writes()
                    .into_iter()
                    .map(|write| self.write_places(Some((write, None))))
                    .collect();
                // That change alters a row of My places, so an open source
                // list closes as it does for a change from any other
                // writer; left open in the page's state, the next Escape
                // or press on that row would only close a list that is no
                // longer shown. The list is handed after every end of a
                // job, so that no change the refresh applied is missed.
                self.places_changed();
                let named = self.name_from_nearby();
                let named =
                    cosmic::task::batch(areas.into_iter().chain([self.write_places(named)]));
                // One line at start tells whether the panel could show the
                // saved forecast before any request, which is otherwise
                // hard to tell from a panel that shows data either way.
                if from_disk {
                    let shown = self.panel_view((self.wall)());
                    if self.refresh.model().is_some() {
                        crate::log(&format!("at start the saved forecast shows {}", shown.text));
                    }
                    // The same for the saved alerts, which the panel shows
                    // as a mark whether or not there is a forecast.
                    crate::log(&match shown.mark {
                        Some(mark) => format!(
                            "at start the panel shows the alert mark: {}",
                            mark_words(&mark)
                        ),
                        None => "at start the panel shows no alert mark".to_owned(),
                    });
                }
                return cosmic::task::batch([named, self.after(job)]);
            }
            Message::Lost(id) => {
                let job = self.refresh.lost(id, (self.clocks)());
                return self.after(job);
            }
            Message::Tick => {
                let job = self.refresh.tick((self.clocks)());
                return self.after(job);
            }
            Message::Wake(number) => {
                self.wake.step(WakeEvent::Ended(number));
                let job = self.refresh.poll((self.clocks)());
                return self.after(job);
            }
            Message::Bounds(bound) => self.bound = bound,
            // The press of the button, the popup's window events, Escape, a
            // change of page and the acts on a page start no round. Two of
            // them touch the refresh: opening the popup reads the active
            // alerts, and opening an alert's full statement reads that
            // alert; either may write the set of read alerts.
            Message::Pressed(button) => {
                self.button = button;
                return self.step_popup(PopupEvent::ButtonPressed);
            }
            Message::Opened(id, size) => {
                if Some(id) == self.core.main_window_id() {
                    // The window holds only the button, so the window's
                    // rectangle is the button's until a press tells more.
                    if self.button.width <= 0.0 {
                        self.button = Rectangle::with_size(size);
                    }
                    return self.step_popup(PopupEvent::MainWindowShown);
                }
                return self.step_popup(PopupEvent::SurfaceShown(id));
            }
            Message::Escape(id) => return self.step_popup(PopupEvent::Escape(id)),
            Message::Closed(id) => return self.step_popup(PopupEvent::SurfaceClosed(id)),
            Message::Show(page) => return self.step_popup(PopupEvent::PageChosen(page)),
            Message::CardPressed(id) => return self.page_act(PageAct::CardPressed(id)),
            Message::HideStatement(id) => return self.page_act(PageAct::HideStatement(id)),
            Message::DayPressed(date) => return self.page_act(PageAct::DayPressed(date)),
            Message::BodyScrolled(offset) => return self.page_act(PageAct::BodyScrolled(offset)),
            Message::HoursScrolled(offset) => return self.page_act(PageAct::HoursScrolled(offset)),
            Message::BackToNow => return self.page_act(PageAct::BackToNow),
            Message::HourPressed(start) => return self.page_act(PageAct::HourPressed(start)),
            Message::ShowAllAlerts => return self.page_act(PageAct::ShowAllAlerts),
            Message::NoAlertsMarkPressed => return self.page_act(PageAct::MarkPressed),
            Message::NoAlertsMarkFocused(focused) => {
                return self.page_act(PageAct::MarkFocused(focused));
            }
            Message::NoAlertsNoteClosed => return self.page_act(PageAct::OutsideNote),
            Message::StatementOpened(id) => {
                self.refresh.statement_opened(&id, (self.wall)());
            }
            Message::OpenLink(address) => return self.step_popup(PopupEvent::LinkPressed(address)),
            Message::LinkOpened => {}
            Message::LinkFailed(address, error) => {
                crate::log(&format!("could not open {address}: {error}"));
            }
            Message::CopyDetails => return self.page_act(PageAct::CopyDetails),
            Message::Blink => {}
            Message::TooltipEntered(open) => {
                return self.step_hint(HintEvent::PointerEntered(open));
            }
            Message::TooltipDelayEnded(number, open) => {
                return self.step_hint(HintEvent::DelayEnded(number, open));
            }
            Message::TooltipLeft => return self.step_hint(HintEvent::PointerLeft),
        }
        Task::none()
    }

    /// Moves the popup by `event` and runs what that asks for.
    fn step_popup(&mut self, event: PopupEvent) -> Task<Message> {
        let effects = self.popup.step(event);
        self.run_popup_effects(effects)
    }

    /// Moves the panel button's tooltip by `event`, against the popup as
    /// it is now, and runs what that asks for.
    fn step_hint(&mut self, event: HintEvent<cosmic::surface::Action<Message>>) -> Task<Message> {
        let popup_open = self.popup.opening().is_some();
        match self.hint.step(event, popup_open) {
            None => Task::none(),
            // The delay is a numbered sleep, so that the end of a delay
            // from an earlier visit of the pointer does not show the
            // tooltip of this one too soon.
            Some(HintEffect::StartDelay(number, open)) => cosmic::task::future(async move {
                tokio::time::sleep(TOOLTIP_DELAY).await;
                Message::TooltipDelayEnded(number, open)
            }),
            Some(HintEffect::Show(open)) => surface_task(open),
            Some(HintEffect::Hide) => {
                surface_task(cosmic::surface::action::destroy_popup(*TOOLTIP_WINDOW))
            }
        }
    }

    /// A user act on a page of the popup. A closed popup has no page, so
    /// no act on it counts.
    fn page_act(&mut self, act: PageAct) -> Task<Message> {
        self.step_popup(PopupEvent::Act(act))
    }

    /// Runs the effects of a step of the popup, in their order.
    fn run_popup_effects(&mut self, effects: Vec<PopupEffect>) -> Task<Message> {
        let mut tasks = Vec::new();
        for effect in effects {
            match effect {
                PopupEffect::TooltipGone => tasks.push(self.step_hint(HintEvent::PopupOpened)),
                PopupEffect::OpenSurface => {
                    if let Some(settings) = self.popup_settings() {
                        tasks.push(surface_task(cosmic::surface::action::app_popup::<Sundog>(
                            |_| cosmic::surface::action::LiveSettings::default(),
                            move |_| settings.clone(),
                            None,
                        )));
                    }
                }
                // Every active alert of the current place counts as read
                // from the open, also the ones behind the line that shows
                // the rest, and the panel's mark stops blinking. It is the
                // open that counts and not the first draw of the popup, so
                // that a popup the compositor never shows still silences
                // the alerts the user asked to see. Closing the popup and
                // the tooltip read nothing.
                PopupEffect::PopupOpened => {
                    let now = (self.wall)();
                    let before = self.mark_frames(now);
                    self.refresh.popup_opened(now);
                    self.log_mark_changed_by_open(before, now);
                }
                PopupEffect::DestroySurface(id) => {
                    tasks.push(surface_task(cosmic::surface::action::destroy_popup(id)));
                }
                // The sway check reads this line to see that the popup
                // reached the screen, since sway's tree lists no popups.
                // An opening by the start option has no grab. The sway check
                // opens each translation's popup that way and fails on a cut
                // text, so the cut texts come first: when the check sees the
                // popup shown, every one of them is in the log already.
                PopupEffect::LogShown(page) => {
                    if self.popup.opening().is_some_and(|open| !open.grab) {
                        for cut in self.cut_texts(page) {
                            crate::log(&format!("text cut: {}", cut.id));
                        }
                    }
                    crate::log(&format!("popup shown: {}", page.name()));
                }
                // The sway check reads these lines to see that the alert
                // section comes first, since it cannot look into the popup.
                PopupEffect::LogBody(line) => crate::log(&format!("popup body: {line}")),
                // The popup is closed already, whatever the opener does, so
                // that the browser it opens is not covered; the call runs
                // as a task of its own, since the portal can be slow.
                PopupEffect::OpenLink(address) => {
                    let opener = self.opener;
                    tasks.push(cosmic::task::future(async move {
                        match opener(address.clone()).await {
                            Ok(()) => Message::LinkOpened,
                            Err(error) => Message::LinkFailed(address, error),
                        }
                    }));
                }
                PopupEffect::Scrolls(scrolls) => self.scrolls.push(scrolls),
                PopupEffect::StatementOpened(id) => tasks.push(cosmic::task::message(
                    cosmic::Action::App(Message::StatementOpened(id)),
                )),
                PopupEffect::CopyDetails => {
                    tasks.push(cosmic::iced::clipboard::write(self.about_view().copy));
                }
                // Only the update's pass after each message asks for it,
                // and computes the page again itself.
                PopupEffect::ComputeAgain => {}
                // The handler of the act runs these, since only it knows
                // what the act would write.
                PopupEffect::Settings(_) => {}
            }
        }
        cosmic::task::batch(tasks)
    }

    /// The settings of the open popup's surface: placed against the button
    /// on the side away from the panel, and as wide and as tall as the
    /// popup may be.
    fn popup_settings(&self) -> Option<SctkPopupSettings> {
        let open = self.popup.opening()?;
        let parent = main_window(&self.core);
        Some(applet_window::forecast_popup_settings(
            self.panel.anchor,
            parent,
            open.id,
            self.button,
            open.grab,
        ))
    }

    /// Applies settings read from the files or chosen on the settings page,
    /// as one change. The fields of the settings page are left as typed.
    fn apply_settings(&mut self, settings: Settings) -> Option<Job> {
        let job = self.refresh.settings_changed(settings, (self.clocks)());
        self.places_changed();
        job
    }

    /// Hands the list of My places to the settings page after each change
    /// of the settings that the applet applies, so that an open source
    /// list closes when its row no longer holds the place it opened for.
    /// The list is handed whether or not it changed, so that no way of
    /// changing it can skip the check.
    fn places_changed(&mut self) {
        let list = places::my_places(&self.held_settings());
        let changed = page::PageEvent::PlacesChanged(list);
        self.popup
            .step(PopupEvent::Part(PartEvent::Settings(changed)));
    }

    /// Hands a user act to the settings page and gives what the page asks
    /// the applet to do. With no popup open, or with another page shown,
    /// the act is dropped and asks for nothing.
    fn settings_act(&mut self, event: page::PageEvent) -> Vec<page::PageEffect> {
        self.popup
            .step(PopupEvent::Act(PageAct::Settings(event)))
            .into_iter()
            .filter_map(|effect| match effect {
                PopupEffect::Settings(effect) => Some(effect),
                _ => None,
            })
            .collect()
    }

    /// Hands a press on a place or a choice of a value to the settings page,
    /// and gives whether the choice is to be applied.
    fn chosen_act(&mut self, event: page::PageEvent) -> bool {
        self.settings_act(event).contains(&page::PageEffect::Choice)
    }

    /// Hands the choice of a value to the settings page, and gives whether
    /// it is to be applied.
    fn chosen(&mut self) -> bool {
        self.chosen_act(page::PageEvent::ValueChosen)
    }

    /// What the panel button shows at `now`, with the system's zone for a
    /// forecast that names none. The sunrise and sunset times of the
    /// tooltip are on the clock of the settings, as the times of the popup
    /// are.
    fn panel_view(&self, now: Time) -> view::Panel {
        let state = view::State {
            system_zone: self.system_zone.as_deref(),
            ..self.refresh.view_state()
        };
        view::panel(&state, now)
    }

    /// Which frames the alert mark shows at `now`; none with no active
    /// alert, and none for a place that gets alerts from no provider, which
    /// holds no list.
    fn mark_frames(&self, now: Time) -> Option<Frames> {
        let state = self.refresh.view_state();
        view::mark_at(&state, now).map(|mark| mark.frames)
    }

    /// Logs the alert mark after an open of the popup that changed its
    /// frames from `before`, in the words of the line at start. The line at
    /// start is written when the read of the saved answers ends, and an
    /// open by the start option may come before or after that read; without
    /// this line, a read that ended first would leave the blinking mark as
    /// the last one logged, and the headless check could not see that the
    /// open stopped the blink. Before the read there is no mark to change,
    /// so an early open logs nothing here.
    fn log_mark_changed_by_open(&self, before: Option<Frames>, now: Time) {
        let state = self.refresh.view_state();
        if let Some(mark) = view::mark_at(&state, now)
            && before != Some(mark.frames)
        {
            crate::log(&format!(
                "the open of the popup changes the alert mark: {}",
                mark_words(&mark)
            ));
        }
    }

    /// The badged frame of the icon file `file` for an alert of `level`,
    /// ringed in `ring`: the kept one when it was made from the same three,
    /// else a new one, which is then kept.
    fn badged_handle(
        &self,
        file: &'static str,
        level: Level,
        ring: String,
    ) -> widget::icon::Handle {
        let mut kept = self.badged.borrow_mut();
        if let Some(badged) = kept.as_ref()
            && badged.file == file
            && badged.level == level
            && badged.ring == ring
        {
            return badged.handle.clone();
        }
        let handle = widget::icon::from_svg_bytes(badged_bytes(file, level, &ring));
        #[cfg(test)]
        self.badged_made.set(self.badged_made.get() + 1);
        *kept = Some(Badged {
            file,
            level,
            ring,
            handle: handle.clone(),
        });
        handle
    }

    /// The large "!" for an alert of `level`: the kept one of its colour,
    /// else a new one, which is then kept. Its bytes are fixed for each
    /// colour and owe nothing to the weather icon, so it does not change
    /// when the icon does, and each colour is made once.
    fn large_handle(&self, level: Level) -> widget::icon::Handle {
        let fill = crate::icons::badge_fill(level);
        let mut kept = self.large.borrow_mut();
        if let Some(large) = kept.iter().find(|large| large.fill == fill) {
            return large.handle.clone();
        }
        let bytes = crate::icons::large_mark(level);
        let handle = widget::icon::from_svg_bytes(bytes);
        #[cfg(test)]
        self.large_made.set(self.large_made.get() + 1);
        kept.push(Large {
            fill,
            #[cfg(test)]
            bytes,
            handle: handle.clone(),
        });
        handle
    }

    /// The writes of the read alerts that their changes asked for since the
    /// last message, none with no cache folder. They run on a blocking
    /// thread; the store's numbers keep an older set from landing last.
    fn write_viewed(&mut self) -> Option<Task<Message>> {
        let effects = self.refresh.take_viewed_effects();
        let store = self.viewed_store.clone()?;
        if effects.is_empty() {
            return None;
        }
        Some(viewed_write(move || {
            for effect in &effects {
                store.hand(effect);
            }
        }))
    }

    /// Moves the watch of the settings by one event and does what the step
    /// asks: starts the quiet time of a reading, or applies the keys it
    /// names, as one change, over the settings that the applet holds.
    fn watch_step(&mut self, event: WatchEvent) -> Task<Message> {
        let (watch, effect) = std::mem::take(&mut self.watch).step(event);
        self.watch = watch;
        match effect {
            None => Task::none(),
            Some(WatchEffect::Timer(number)) => cosmic::task::future(async move {
                tokio::time::sleep(WATCH_QUIET).await;
                Message::Settled(number)
            }),
            Some(WatchEffect::Apply(takes)) => {
                // The open page then shows the new values in every item,
                // while what the user typed in its fields stays: a change
                // made elsewhere never wipes a half-typed text.
                let mut settings = self.held_settings();
                for take in &takes {
                    take.apply_to(&mut settings);
                }
                let job = self.apply_settings(settings);
                self.after(job)
            }
        }
    }

    /// Tells the watch of the settings which keys the applet just changed
    /// and wrote itself, by the write of number `ticket`, with the values
    /// written. A reading taken before the change then leaves them as the
    /// user chose them, also when the write fails and no newer reading
    /// comes; the step asks for nothing.
    fn watch_own(&mut self, ticket: u64, keys: Vec<Key>, written: Settings) {
        let task = self.watch_step(WatchEvent::Own(ticket, keys, written));
        drop(task);
    }

    /// The order of the settings' writes with the number of a new write in
    /// it. The number is taken now, in the update, so that the write lands
    /// after every write asked for before it, whichever thread runs first.
    fn new_write(&self) -> (WriteOrder, u64) {
        (self.write_order.clone(), self.write_order.ticket())
    }

    /// Runs the write of number `ticket` of the settings on a blocking
    /// thread, since it touches the disk and the update must return at
    /// once. Its end comes back as one message, which tells the watch of
    /// the settings whether the values written are still to come back.
    fn write(
        &mut self,
        ticket: u64,
        write: impl FnOnce(&Folder) -> bool + Send + 'static,
    ) -> Task<Message> {
        let folder = self.config_folder.clone();
        cosmic::task::future(async move {
            // A write that ended early gives no sign that the files hold
            // the change, so it counts as a write that failed.
            let landed = off_update("settings write", move || write(&folder))
                .await
                .unwrap_or(false);
            Message::WriteEnded {
                number: ticket,
                landed,
            }
        })
    }

    /// The settings as the applet holds them: the defaults until the read
    /// at start has answered.
    fn held_settings(&self) -> Settings {
        self.refresh.settings().cloned().unwrap_or_default()
    }

    /// What an action on My places does to the settings as the applet
    /// holds them.
    fn places_outcome(&self, action: places::Action) -> places::Outcome {
        places::act(&self.held_settings(), action)
    }

    /// Applies the outcome of an action on My places at once, as one
    /// change, and hands back what it writes, with the job of the round of
    /// a new place. An outcome that changes no key gives nothing to write,
    /// and neither does a full list, whose message the page shows.
    fn apply_places(&mut self, outcome: places::Outcome) -> Option<Applied> {
        match outcome {
            places::Outcome::Write(write) => {
                let settings = write.applied_to(&self.held_settings());
                let job = self.apply_settings(settings);
                Some((write, job))
            }
            // The choice of the source of new places writes its one key
            // through `choose_key`, as the other single keys do; no action
            // of the list gives it here.
            places::Outcome::Key(_) | places::Outcome::Nothing | places::Outcome::Full => None,
        }
    }

    /// Does an action on My places, as `apply_places` says.
    fn act_on_places(&mut self, action: places::Action) -> Option<Applied> {
        let outcome = self.places_outcome(action);
        self.apply_places(outcome)
    }

    /// A press on the result at `index` of the list: the place is added to
    /// My places with its label as its name and made current. The list,
    /// its message and the search field are cleared, except when the list
    /// of places is full, where the results stay to be pressed again once
    /// a place is removed.
    fn add_result(&mut self, index: usize) -> Option<Applied> {
        let entry = self.popup.opening()?.settings.result(index)?;
        let outcome = self.places_outcome(places::Action::Add(entry));
        let event = page::PageEvent::ResultUsed(index, adding(&outcome));
        self.add_with(event, outcome)
    }

    /// Enter or `Add` on the coordinates field: a text that reads adds its
    /// place to My places with no name and makes it current, and the field
    /// is emptied; a refused text shows its message and changes nothing. A
    /// text that could not be added since the list is full stays in the
    /// field.
    fn add_coordinates(&mut self) -> Option<Applied> {
        let typed = self.popup.opening()?.settings.coordinates_field();
        match page::typed_place(typed) {
            Err(message) => {
                self.settings_act(page::PageEvent::CoordinatesAdded(Err(message)));
                None
            }
            Ok(entry) => {
                let outcome = self.places_outcome(places::Action::Add(entry));
                let event = page::PageEvent::CoordinatesAdded(Ok(adding(&outcome)));
                self.add_with(event, outcome)
            }
        }
    }

    /// Hands an add to the settings page, and applies `outcome` when the
    /// page asks for it.
    fn add_with(&mut self, event: page::PageEvent, outcome: places::Outcome) -> Option<Applied> {
        if self.settings_act(event).contains(&page::PageEffect::Add) {
            self.apply_places(outcome)
        } else {
            None
        }
    }

    /// A press on the row at `index` of My places, drawn with the place
    /// text `drawn`, makes its place current.
    fn choose_place(&mut self, index: usize, drawn: Option<String>) -> Option<Applied> {
        if !self.still_drawn(index, drawn) || !self.chosen_act(page::PageEvent::PlaceChosen(index))
        {
            return None;
        }
        self.act_on_places(places::Action::Choose(index))
    }

    /// Whether the row at `index` of My places still holds the place it
    /// was drawn with. Another program can change the list between the
    /// drawing and the press, and so can an earlier press handled in the
    /// same batch, as the toolkit hands over every press made before the
    /// next drawing at once. Such a press is dropped whole: by its index
    /// alone it would make another place current or remove another place,
    /// and it leaves the message under the coordinates field too.
    fn still_drawn(&self, index: usize, drawn: Option<String>) -> bool {
        let list = places::my_places(&self.held_settings());
        list.get(index).map(page::place_text) == Some(drawn)
    }

    /// A press on an entry of the open source list of the row at `index`.
    /// An entry that cannot serve the place is drawn with no press, and
    /// if its press came anyway it would leave the list open and change
    /// nothing. Any other entry closes the list, and sets the source when
    /// it is not the place's own already; a change that gives the current
    /// place another provider starts its forecast over. A press handled
    /// after that row's list has closed, as a change of My places closes
    /// it, is dropped.
    fn set_source(&mut self, index: usize, source: Option<&'static str>) -> Option<Applied> {
        // With no row at `index` there is no place to serve, so the press
        // is taken as one on a greyed entry.
        let list = places::my_places(&self.held_settings());
        let serves = list
            .get(index)
            .is_some_and(|entry| places::may_choose(entry, source));
        let event = page::PageEvent::SourceChosen {
            row: index,
            source,
            serves,
        };
        let set = self
            .settings_act(event)
            .into_iter()
            .find_map(|effect| match effect {
                page::PageEffect::SetSource(row, source) => Some((row, source)),
                _ => None,
            });
        let (row, source) = set?;
        self.act_on_places(places::Action::SetSource(row, source))
    }

    /// A press on the delete button of the row at `index`, drawn with the
    /// place text `drawn`, removes it.
    fn remove_place(&mut self, index: usize, drawn: Option<String>) -> Option<Applied> {
        if !self.still_drawn(index, drawn) || !self.chosen_act(page::PageEvent::PlaceRemoved(index))
        {
            return None;
        }
        self.act_on_places(places::Action::Remove(index))
    }

    /// A place added by its coordinates takes the name of the place nearby
    /// that its forecast gives, once a forecast of it has arrived, so that
    /// the row reads as a place rather than as two numbers.
    fn name_from_nearby(&mut self) -> Option<Applied> {
        let nearby = self.refresh.model()?.nearby.clone()?;
        self.act_on_places(places::Action::Nearby(nearby))
    }

    /// The task that writes what an action on My places changed, off the
    /// update, with the round of a new place.
    fn write_places(&mut self, applied: Option<Applied>) -> Task<Message> {
        match applied {
            Some((write, job)) => {
                let (order, ticket) = self.new_write();
                let values = write.applied_to(&self.held_settings());
                self.watch_own(ticket, write.keys(), values);
                let written =
                    self.write(ticket, move |folder| order.places(ticket, &write, folder));
                cosmic::task::batch([written, self.after(job)])
            }
            None => Task::none(),
        }
    }

    /// Puts every setting back to its default at once, as one change, and
    /// gives the task that writes the keys and removes the applet's files
    /// from the cache folder. The defaults have no place, so a round that
    /// runs is abandoned and none starts. The writes and the removals run
    /// off the update, each after the writes asked for before it: the keys
    /// in the order of the settings' writes, the answers after a round
    /// that is writing, and the file of the read alerts after every older
    /// write of it, so that nothing written before the press comes back.
    fn restore_defaults(&mut self) -> Task<Message> {
        let defaults = Settings::default();
        let (order, ticket) = self.new_write();
        self.watch_own(ticket, crate::config::KEYS.to_vec(), defaults.clone());
        self.refresh.restore(defaults, (self.clocks)());
        // The empty set is not written: its file is removed instead, after
        // the cache files, on the same thread.
        let viewed = self.refresh.take_viewed_effects();
        self.places_changed();
        let written = self.write(ticket, move |folder| order.defaults(ticket, folder));
        let removals = self.refresh.removals();
        let store = self.viewed_store.clone();
        let removed = cache_removal(move || {
            for (disk, kinds) in removals {
                disk.remove_kinds(kinds);
            }
            if let Some(store) = store {
                for effect in &viewed {
                    store.hand(effect);
                }
            }
        });
        cosmic::task::batch([written, removed, self.after(None)])
    }

    /// The task of `write_key` for a setting chosen on the settings page,
    /// when the page takes the choice; none when it does not. The lists
    /// send a message for the entry already chosen too, and a switch
    /// pressed twice before the next drawing sends its new value twice: a
    /// value that the setting has already is no choice, so it writes
    /// nothing and leaves the message under the coordinates field.
    fn choose_key(&mut self, write: KeyWrite) -> Task<Message> {
        if self.shown_already(write) || !self.chosen() {
            return Task::none();
        }
        self.write_key(write)
    }

    /// Whether `write` leaves the settings page as it is drawn: its value
    /// is the one its item shows as chosen. That is also the case for a
    /// value that differs from the setting but shows as the same entry,
    /// such as the shortest interval for a configured one below it.
    fn shown_already(&self, write: KeyWrite) -> bool {
        let held = self.held_settings();
        let changed = write.applied_to(&held);
        changed == held || self.page_with(&changed) == self.page_with(&held)
    }

    /// Applies a setting other than the place at once and gives the task
    /// that writes its key, with the job that the change starts, if any. A
    /// new unit, clock, decimal mark, alert mark or alert icon only changes
    /// what is shown, and a new source for added places only applies to the
    /// next place added. A new interval moves the next round, as from the
    /// config. The switch for the US alerts of a place whose forecast comes
    /// from another source, when it gives the current place alerts, asks
    /// for them at once.
    fn write_key(&mut self, write: KeyWrite) -> Task<Message> {
        let job = self.apply_settings(write.applied_to(&self.held_settings()));
        let values = write.applied_to(&self.held_settings());
        let (order, ticket) = self.new_write();
        self.watch_own(ticket, vec![write.key()], values);
        let written = self.write(ticket, move |folder| order.key(ticket, write, folder));
        cosmic::task::batch([written, self.after(job)])
    }

    /// Starts a search of the search field's text, unless it is too short.
    /// Only the last search's answer is shown. The count moves only when a
    /// request is sent: a text too short to search sends none, and moving
    /// it then would drop the answer of the search still under way from
    /// the About page.
    fn search(&mut self) -> Option<SearchJob> {
        let sent = page::PageEvent::SearchSent {
            last: self.last_search,
        };
        let (id, text) = self
            .settings_act(sent)
            .into_iter()
            .find_map(|effect| match effect {
                page::PageEffect::Send(id, text) => Some((id, text)),
                _ => None,
            })?;
        self.last_search = id;
        Some(SearchJob {
            id,
            text,
            geocoder: self.geocoder.clone(),
        })
    }

    /// The settings page as it is drawn now, from memory only; with no
    /// popup open, as a new opening shows it.
    fn settings_view(&self) -> SettingsView {
        let mut shown = self.page_with(&self.held_settings());
        // The pictures of the alert icon follow the panel as it is now, so
        // a new weather icon or alert level shows in them too.
        let panel = self.panel_view((self.wall)());
        shown.alert_icon.pictures = page::AlertPictures {
            level: panel.mark.map(|mark| mark.level),
            file: view::badged_file(panel.icon),
        };
        shown
    }

    /// The settings page with `settings` in place of the applet's, and the
    /// pictures of the alert icon of a panel that shows nothing yet.
    fn page_with(&self, settings: &Settings) -> SettingsView {
        let start = SettingsPage::default();
        page::settings_view(
            self.popup.opening().map_or(&start, |open| &open.settings),
            page::Inputs {
                attribution: self.geocoder.attribution(),
                settings,
                system: self.refresh.system(),
            },
        )
    }

    /// The About page at the time of the wall clock, from memory only.
    fn about_view(&self) -> about::AboutView {
        let now = (self.wall)();
        let settings = self.held_settings();
        // The list as the settings page shows it, so that the counts agree.
        let places = places::my_places(&settings);
        about::about_view(&about::Inputs {
            version: self.build.version,
            package: self.build.package,
            places: &places,
            new_place_source: settings.new_place_source.as_deref(),
            alerts_with_other_sources: settings.alerts_with_other_sources,
            providers: self.refresh.providers(),
            states: self.refresh.source_states(),
            now,
            search: about::SearchState {
                // A clock that moved back gives an answer of just now.
                age_seconds: self
                    .search_answer
                    .as_ref()
                    .map(|(at, _)| now.seconds_since(*at).max(0)),
                error: self
                    .search_answer
                    .as_ref()
                    .and_then(|(_, error)| error.clone()),
            },
            search_source: self.geocoder.source(),
        })
    }

    /// The forecast page at the time of the wall clock, from memory only,
    /// with what the user opened in the open popup; with none open, as a
    /// new opening shows it.
    fn forecast_view(&self) -> ForecastView {
        self.forecast_view_at((self.wall)())
    }

    /// The forecast page of [`Self::forecast_view`] at `now`, for a caller
    /// that has already read the wall clock and needs the page of that same
    /// moment.
    fn forecast_view_at(&self, now: Time) -> ForecastView {
        let expansions = self.read_opening(|open| popup::Expansions {
            pressed: open.selection.day.date(),
            hour: open.selection.hour,
        });
        self.forecast_view_with(expansions, now)
    }

    /// What `read` gives of the open popup's opening; with no popup open,
    /// of a new opening of the forecast page, as the next one starts.
    fn read_opening<T>(&self, read: impl FnOnce(&Opening) -> T) -> T {
        match self.popup.opening() {
            Some(open) => read(open),
            None => read(&Opening::new(Page::Forecast, false)),
        }
    }

    /// The forecast page at `now` with the day and the hour of `expansions`
    /// pressed and selected in place of the opening's.
    fn forecast_view_with(&self, expansions: popup::Expansions, now: Time) -> ForecastView {
        // The cards as the list of this moment leaves them. After a message
        // the opening's cards already follow it and this changes nothing;
        // a page computed at another time, or with no popup open, gets the
        // same cards that a list computed then would give.
        let listed = self.listed_alerts(now);
        let cards =
            self.read_opening(|open| open.cards.step(popup::CardsEvent::ListComputed(listed)).0);
        let state = self.refresh.view_state();
        let model = state.data.model().copied();
        let zone = texts::place_zone(
            model.and_then(|m| m.time_zone.as_deref()),
            self.system_zone.as_deref(),
        );
        // The place, the model and the error all come from the one state
        // of the forecast data, so that the page cannot show a forecast
        // with no place. Before the settings are read there is no place
        // text, and the page shows the one with no place. The alert list,
        // the alert error and the statement of a place without alerts come
        // from the one state of the alerts in the same way, so that the
        // page and the panel never decide differently.
        let place = self.refresh.place();
        popup::forecast_view(&popup::Inputs {
            model,
            now,
            unit: state.unit,
            refresh_minutes: state.refresh_minutes,
            place_name: self.refresh.settings().and_then(Settings::place_name),
            place: place.as_ref().map(|p| p.text.as_str()),
            error: state.data.error().copied(),
            zone: &zone,
            alerts: state.alerts.list().copied(),
            alert_error: state.alerts.error().copied(),
            cards: &cards,
            clock: state.clock,
            decimal_mark: self.refresh.decimal_mark(),
            coordinates: state.place,
            expansions,
            alert_source: &self.refresh.alert_source(),
            // A change of the place or of its provider drops the model at
            // once, so the provider of the current place made the model.
            forecast_provider: self.refresh.settings().and_then(places::provider),
        })
    }

    /// The IDs of the alerts whose cards the forecast page shows at `now`,
    /// in order, from the one state of the alerts.
    fn listed_alerts(&self, now: Time) -> Vec<String> {
        let place = self.refresh.place();
        popup::listed_ids(
            self.refresh.view_state().alerts.list().copied(),
            place.as_ref().map(|p| p.text.as_str()),
            now,
        )
    }

    /// The page that the popup shows, without its frame, as the view draws
    /// it, for the tests that lay out a page on its own.
    #[cfg(test)]
    fn popup_content(&self, page: Page) -> Element<'_, Message> {
        let forecast = self.shown_forecast();
        let cap = self.popup_cap(&forecast);
        self.page_content(page, forecast, cap)
    }

    /// The page that the popup shows, without its frame, with a click from
    /// an assistive tool sent to the button that it names. The forecast
    /// page `forecast` and the most height `cap` come from the caller, which
    /// also needs them for the frame, so the page is measured once a view.
    fn page_content(&self, page: Page, forecast: ForecastView, cap: f32) -> Element<'_, Message> {
        // The settings page and the About page show no alert, so only the
        // forecast page needs the forecast.
        let content = match page {
            Page::Forecast => {
                let open = self.popup.opening();
                let note = open.map_or(MarkNote::START, |open| open.note);
                let hours_offset = open.map_or(0.0, |open| open.hours_offset);
                forecast::forecast_page_with(forecast, note, hours_offset, cap)
            }
            Page::Settings => settings_page(self.settings_view()),
            Page::About => about_ui::about_page(self.about_view()),
        };
        buttons::assistive_clicks(content)
    }

    /// The texts of `page` that the language in use makes too long for the
    /// popup at its least width, each built anew from the applet's state.
    fn cut_texts(&self, page: Page) -> Vec<fit::Cut> {
        fit::cut_texts(|| match page {
            Page::Forecast => {
                let shown = self.forecast_view();
                fit::Shown {
                    element: forecast::forecast_page_with(
                        shown.clone(),
                        MarkNote::START,
                        0.0,
                        fit::NO_CAP,
                    ),
                    forecast: Some(shown),
                }
            }
            Page::Settings => fit::Shown {
                element: settings_page(self.settings_view()),
                forecast: None,
            },
            Page::About => fit::Shown {
                element: about_ui::about_page(self.about_view()),
                forecast: None,
            },
        })
    }

    /// The forecast page as the open popup shows it, or as it would open.
    fn shown_forecast(&self) -> ForecastView {
        self.popup
            .opening()
            .and_then(|open| open.forecast.clone())
            .unwrap_or_else(|| self.forecast_view())
    }

    /// The most height of the popup while it shows the forecast page
    /// `shown`, measured in the theme's font from the same page with no day
    /// pressed and no hour selected, so that a press neither grows nor
    /// shrinks the popup.
    fn popup_cap(&self, shown: &ForecastView) -> f32 {
        let width = forecast::popup_width(shown);
        if shown.pressed.is_none() && shown.hour_text.is_none() {
            forecast::popup_cap(shown, width)
        } else {
            let plain = self.forecast_view_with(popup::Expansions::default(), (self.wall)());
            forecast::popup_cap(&plain, width)
        }
    }

    /// The popup with its frame, sized to its content. Every page takes the
    /// width and the most height that the forecast page needs in the
    /// theme's font, so that the popup does not change its width or where
    /// its pages start to scroll when the user goes to another page.
    fn popup_view(&self, page: Page) -> Element<'_, Message> {
        let shown = self.shown_forecast();
        let width = forecast::popup_width(&shown);
        let cap = self.popup_cap(&shown);
        let frame = widget::container(self.page_content(page, shown, cap))
            .padding(POPUP_PADDING)
            .width(Length::Fixed(width))
            .class(theme::Container::custom(applet_window::popup_frame));
        autosize::autosize(frame, POPUP_AUTOSIZE_ID.clone())
            .limits(applet_window::forecast_popup_limits_under(cap))
            .into()
    }

    /// The limits that `view` gives the widget that sizes the window, from
    /// the last bound that the panel suggested.
    fn window_limits(&self) -> Limits {
        applet_window::window_limits(self.bound)
    }

    /// The tasks that follow a change of the refresh: the job it handed
    /// back, run on a thread of its own, and the sleep until the time of
    /// the next round that the wake-up asks for, if any.
    fn after(&mut self, job: Option<Job>) -> Task<Message> {
        let mut tasks: Vec<cosmic::Task<Message>> = Vec::new();
        if let Some(job) = job {
            let id = job.id();
            tasks.push(cosmic::task::future(async move {
                match tokio::task::spawn_blocking(move || job.run()).await {
                    Ok(done) => Message::Done(Box::new(done)),
                    Err(_) => Message::Lost(id),
                }
            }));
        }
        let now = (self.clocks)();
        let due = self.refresh.due(now);
        if let Some(sleep) = self.wake.step(WakeEvent::Due { due, now: now.boot }) {
            // The sleep runs on the monotonic clock, which stops during a
            // suspend; the tick once every `TICK` catches a round that came
            // due while the system slept.
            tasks.push(cosmic::task::future(async move {
                tokio::time::sleep(sleep.length).await;
                Message::Wake(sleep.number)
            }));
        }
        cosmic::task::batch(tasks)
    }
}

/// The tooltip of the panel button against the popup. libcosmic's tooltip
/// widget only tells when the pointer comes onto the button and when it
/// leaves; the applet waits the delay itself, and `step` alone decides
/// whether the tooltip shows. No step shows it while the popup is open:
/// both are placed against the button, so the tooltip would cover the
/// popup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Hint {
    state: HintState,
    /// The number of the last delay started. Each new delay takes the
    /// next number, so that the end of an older one is told apart.
    delays: u64,
}

/// Where the panel button's tooltip is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HintState {
    /// The pointer is off the button.
    #[default]
    Away,
    /// The pointer rests on the button, and the delay with this number
    /// runs.
    Waiting(u64),
    /// The tooltip shows.
    Shown,
    /// The pointer is on the button and the tooltip stays away, because
    /// the popup was open when the pointer came or when the delay ended.
    /// The widget tells of no new coming while the pointer stays, so the
    /// tooltip shows again only after the pointer leaves and comes back.
    KeptAway,
}

/// What moves the panel button's tooltip. `Open` is the action that opens
/// the tooltip's surface, which the widget hands over when the pointer
/// comes and which travels with the delay.
#[derive(Clone, Debug, PartialEq)]
enum HintEvent<Open> {
    PointerEntered(Open),
    DelayEnded(u64, Open),
    PointerLeft,
    PopupOpened,
}

/// What the applet does after a step of the panel button's tooltip.
#[derive(Clone, Debug, PartialEq)]
enum HintEffect<Open> {
    /// A delay with this number starts, and gives the action back when it
    /// ends.
    StartDelay(u64, Open),
    /// The tooltip opens by this action.
    Show(Open),
    /// The tooltip's surface is destroyed.
    Hide,
}

impl Hint {
    /// Moves the tooltip by `event`, with the popup open when
    /// `popup_open` is set, and gives what the applet must do.
    fn step<Open>(&mut self, event: HintEvent<Open>, popup_open: bool) -> Option<HintEffect<Open>> {
        use HintState::{Away, KeptAway, Shown, Waiting};
        let (next, effect) = match (self.state, event) {
            (Away, HintEvent::PointerEntered(_)) if popup_open => (KeptAway, None),
            (Away, HintEvent::PointerEntered(open)) => {
                self.delays += 1;
                (
                    Waiting(self.delays),
                    Some(HintEffect::StartDelay(self.delays, open)),
                )
            }
            // A press during the delay opens the popup and leaves the delay
            // running; its end meets the popup as it is then.
            (Waiting(last), HintEvent::DelayEnded(number, _)) if number == last && popup_open => {
                (KeptAway, None)
            }
            (Waiting(last), HintEvent::DelayEnded(number, open)) if number == last => {
                (Shown, Some(HintEffect::Show(open)))
            }
            (Shown, HintEvent::PointerLeft) => (Away, Some(HintEffect::Hide)),
            (Shown, HintEvent::PopupOpened) => (KeptAway, Some(HintEffect::Hide)),
            (_, HintEvent::PointerLeft) => (Away, None),
            // The end of an older delay, a second coming in one visit, or
            // an open of the popup with no tooltip on the screen.
            (state, _) => (state, None),
        };
        self.state = next;
        effect
    }
}

/// The ID of the window of the panel button, which the tooltip and the
/// popup are placed against; the reserved ID before libcosmic has set it.
fn main_window(core: &Core) -> window::Id {
    core.main_window_id().unwrap_or(window::Id::RESERVED)
}

/// Runs `work` on a blocking thread, since it touches the disk or the
/// network and the update must return at once. It gives `None` when the
/// thread ended before the work did, which happens only when the work
/// panicked or the runtime shut down. Such an end logs one line with
/// `task`, the name of the work, because the applet then goes on with its
/// defaults or without the change, and the log is all a user can send to
/// explain why a place or a choice was lost.
async fn off_update<T: Send + 'static>(
    task: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let ended = tokio::task::spawn_blocking(work).await;
    if ended.is_err() {
        crate::log(&format!("{task} ended early"));
    }
    ended.ok()
}

/// Runs `work`, which sends no message, off the update.
fn quiet_task(task: &'static str, work: impl FnOnce() + Send + 'static) -> Task<Message> {
    cosmic::Task::future(off_update(task, work)).discard()
}

/// The read of the settings and of the read alerts at start. A read that
/// ended early gives the default settings, with which the read alerts
/// start empty.
fn start_read(read: impl FnOnce() -> (Settings, Viewed) + Send + 'static) -> Task<Message> {
    cosmic::task::future(async move {
        match off_update("settings read", read).await {
            Some((settings, viewed)) => Message::Started(settings, viewed),
            None => Message::StartFailed(Settings::default()),
        }
    })
}

/// The write of the read alerts that `write` makes.
fn viewed_write(write: impl FnOnce() + Send + 'static) -> Task<Message> {
    quiet_task("viewed alerts write", write)
}

/// The removal of the applet's files from the cache folder that `remove`
/// makes.
fn cache_removal(remove: impl FnOnce() + Send + 'static) -> Task<Message> {
    quiet_task("cache files removal", remove)
}

/// Hands a surface action to libcosmic, which opens or closes the surface.
fn surface_task(action: cosmic::surface::Action<Message>) -> Task<Message> {
    cosmic::task::message(cosmic::Action::Surface(action))
}

/// The alert mark in the words of the log: its level, the colour of its
/// badge and its frames, such as `severe, #E5484D, blink`.
fn mark_words(mark: &view::Mark) -> String {
    format!(
        "{}, {}, {}",
        mark.level.name(),
        mark.badge,
        mark.frames.name()
    )
}

/// The opacity of the muted style, in which secondary texts such as the
/// line of a failed alert request are drawn: low enough to set them apart
/// from the texts they follow, high enough to stay readable.
const MUTED_ALPHA: f32 = 0.7;

/// The muted style outside every card: the theme's colour for text on the
/// background at a reduced opacity, so that it follows a dark and a light
/// theme. Inside a card, whose texts take another colour, the muted style
/// is `card_muted_text`.
fn muted_text(theme: &cosmic::Theme) -> cosmic::iced::widget::text::Style {
    coloured(muted(theme))
}

/// A text style that sets only the colour, `colour`, and leaves the rest
/// to the toolkit. The views build every style of one colour with it.
fn coloured(colour: Color) -> cosmic::iced::widget::text::Style {
    cosmic::iced::widget::text::Style {
        color: Some(colour),
        ..Default::default()
    }
}

/// The text of a card in the card's own text colour. A text drawn inside
/// a button or on a note sets it itself, since the button's or the page's
/// colour could lack contrast on the card.
fn card_text(theme: &cosmic::Theme) -> cosmic::iced::widget::text::Style {
    coloured(on_card(theme))
}

fn muted(theme: &cosmic::Theme) -> Color {
    Color {
        a: MUTED_ALPHA,
        ..on_background(theme)
    }
}

/// The muted style inside a card: the colour of the card's own texts at
/// the same reduced opacity. A card is libcosmic's primary container,
/// whose texts are not in the background's text colour, and in a dark
/// theme the two differ, so the background's colour would make a muted
/// line of a card darker than the texts it stands beside.
fn card_muted_text(theme: &cosmic::Theme) -> cosmic::iced::widget::text::Style {
    coloured(card_muted(theme))
}

fn card_muted(theme: &cosmic::Theme) -> Color {
    Color {
        a: MUTED_ALPHA,
        ..on_card(theme)
    }
}

/// The colour of the texts of a card, libcosmic's primary container.
fn on_card(theme: &cosmic::Theme) -> Color {
    theme.cosmic().primary(theme.transparent).on.into()
}

/// Picks the events the applet acts on out of all window events: the
/// panel's suggested size, which it sends as the bounds of a Wayland
/// configure of the main window; the first showing of a window or popup;
/// and Escape.
fn window_events(event: Event, _status: event::Status, window: window::Id) -> Option<Message> {
    match event {
        Event::PlatformSpecific(PlatformSpecific::Wayland(wayland::Event::Window(
            wayland::WindowEvent::SuggestedBounds(bound),
        ))) => Some(Message::Bounds(bound)),
        Event::Window(window::Event::Opened { size, .. }) => Some(Message::Opened(window, size)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::Escape),
            ..
        }) => Some(Message::Escape(window)),
        _ => None,
    }
}

mod about_ui;
mod alerts;
mod blink;
mod body_scroll;
mod buttons;
mod fit;
mod forecast;
mod hours;
mod measure;
mod panel_button;
mod popup_state;
mod settings_ui;
mod spacing;
mod watch;
use blink::blink_timer;
pub(crate) use blink::{BlinkCycle, BlinkEvent, Frame};
#[cfg(test)]
use panel_button::{button_content, drawn_metrics, on_background_icon};
use panel_button::{file_icon, icon_bytes, on_background, panel_button};
use popup_state::{MarkNote, Opening, PageAct, PartEvent, Popup, PopupEffect, PopupEvent};
#[cfg(test)]
use popup_state::{NoteEvent, Surface};
use settings_ui::settings_page;
use watch::{Watch, WatchEffect, WatchEvent};

/// Whether an add to My places took place, as the settings page reads it:
/// a place listed already is made current, which counts as added.
fn adding(outcome: &places::Outcome) -> page::Adding {
    match outcome {
        places::Outcome::Full => page::Adding::Full,
        places::Outcome::Write(_) | places::Outcome::Key(_) | places::Outcome::Nothing => {
            page::Adding::Added
        }
    }
}

#[cfg(test)]
mod about_tests;
#[cfg(test)]
mod alert_machines_tests;
#[cfg(test)]
mod alert_source_tests;
#[cfg(test)]
mod alert_steps_tests;
#[cfg(test)]
mod blink_tests;
#[cfg(test)]
mod buttons_tests;
#[cfg(test)]
mod day_text_tests;
#[cfg(test)]
mod expansion_tests;
#[cfg(test)]
mod fit_tests;
#[cfg(test)]
mod font_tests;
#[cfg(test)]
mod hours_tests;
#[cfg(test)]
mod mark_state_tests;
#[cfg(test)]
mod no_alerts_tests;
#[cfg(test)]
mod popup_machine_tests;
#[cfg(test)]
mod popup_viewed_tests;
#[cfg(test)]
mod restore_tests;
#[cfg(test)]
mod settings_machine_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod source_line_tests;
#[cfg(test)]
mod source_tests;
#[cfg(test)]
mod spacing_tests;
#[cfg(test)]
mod start_log_tests;
#[cfg(test)]
mod test_applet;
#[cfg(test)]
mod test_page;
#[cfg(test)]
mod tooltip_tests;
#[cfg(test)]
mod wake_tests;
#[cfg(test)]
mod watch_tests;

#[cfg(test)]
mod tests;
