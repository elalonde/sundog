//! The panel button: the libcosmic application that the panel embeds.

use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use cosmic::app::{Core, Task};
use cosmic::iced::event::{self, PlatformSpecific, wayland};
use cosmic::iced::keyboard::{self, key::Named};
use cosmic::iced::runtime::platform_specific::wayland::popup::SctkPopupSettings;
use cosmic::iced::{
    Alignment, Color, Event, Length, Limits, Rectangle, Size, Subscription, window,
};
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
use crate::panel::{Anchor, Metrics, PanelInputs, TextStyle};
use crate::places;
use crate::popup::{
    self, BodyScroll, ForecastView, Page, Scrolls, Selection, SelectionEvent, StripScroll,
};
use crate::provider::alerts::Level;
use crate::refresh::{Done, Job, Refresh};
use crate::schedule::{Clocks, TICK, WakeEvent, WakeUp};
use crate::settings::{self as page, SettingsPage, SettingsView};
use crate::system::{PANEL_CLOCK_ID, PanelClock, System};
use crate::texts;
use crate::time::Time;
use crate::view::{self, Frames};
use crate::viewed::{self, Viewed};
use crate::window::{self as applet_window, Layout, SPACING};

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

/// Whether the popup is open, and what lives for one opening of it.
///
/// Only `step` changes it. Everything that belongs to one opening is held
/// by `Open` alone, so that a close drops it whole and the next opening
/// starts from nothing kept. Kept in separate fields instead, each reset
/// in part at an open or a close, a text typed while no popup was open
/// showed in the next one, and a press before the panel window was shown
/// opened a second popup over the first.
#[derive(Clone, Debug, PartialEq)]
enum Popup {
    /// The panel window is not shown yet. The page is the one that the
    /// start option asks for, which opens once the window is shown.
    Starting(Option<Page>),
    /// No popup is open.
    Closed,
    /// One popup is open.
    Open(Box<Opening>),
}

/// One opening of the popup: its surface, its page and what the user did
/// on its pages since it opened.
#[derive(Clone, Debug, PartialEq)]
struct Opening {
    id: window::Id,
    /// Whether it took the pointer grab, which only a press can give.
    grab: bool,
    page: Page,
    /// The note under the mark of a place that gets no alerts, which opens
    /// after a press on the mark or while the mark has the keyboard focus,
    /// for a user who cannot hover to see its tooltip.
    note: MarkNote,
    /// The settings page's typed texts, last search and open list. They
    /// stay through a change of page within the opening.
    settings: SettingsPage,
    /// Whether the line of the hidden alert cards was pressed, and which
    /// card is hidden, collapsed or expanded. It holds through a change of
    /// page and ends with the opening.
    cards: popup::AlertCards,
    /// The pressed day of the row of days, and the start of the selected
    /// hour of the hours strip, whose text opens under the hours card. They
    /// are one value, so that they change together, through
    /// `Selection::step`: in `step_day`, and in `computed` when a new page
    /// no longer has the day or the hour.
    selection: Selection,
    /// Where the body of the forecast page stands, as its scrollable last
    /// reported it. The page is built anew when it comes back from another
    /// page, and is put back here.
    body_offset: f32,
    /// Where the strip of the hours stands, as it last reported it, which
    /// places the point of the selected hour's card under its column.
    hours_offset: f32,
    /// The forecast page, computed when the popup opens and again after
    /// each message, so that its age, its `Now` row and the hours that
    /// ended follow the clock, the forecast and the settings without a
    /// reopening. None until the first computation.
    forecast: Option<ForecastView>,
    /// The order of the forecast page's body as last logged, so that each
    /// change is logged once.
    logged_body: Option<String>,
}

impl Opening {
    /// A new opening on `page`, with every part in its start state: the
    /// note closed, the settings page empty, every card collapsed with the
    /// line of the others in place, no day pressed, no hour selected and
    /// the body at its top. Its forecast page is computed from the inputs of the moment,
    /// never kept from an earlier opening.
    fn new(page: Page, grab: bool) -> Opening {
        Opening {
            id: window::Id::unique(),
            grab,
            page,
            note: MarkNote::START,
            settings: SettingsPage::default(),
            cards: popup::AlertCards::START,
            selection: Selection::default(),
            body_offset: 0.0,
            hours_offset: 0.0,
            forecast: None,
            logged_body: None,
        }
    }

    /// The row of days of the forecast page as last computed, which a
    /// press is checked against; empty before the first computation and
    /// with no forecast.
    fn row(&self) -> Vec<popup::RowDay> {
        self.forecast
            .as_ref()
            .map(ForecastView::row)
            .unwrap_or_default()
    }

    /// The starts of the columns of the hours strip as last computed, which
    /// a press on a column is checked against.
    fn strip(&self) -> Vec<Time> {
        self.forecast
            .as_ref()
            .map(ForecastView::strip)
            .unwrap_or_default()
    }
}

/// The surface of an open popup, its page and whether it took the grab.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Surface {
    id: window::Id,
    page: Page,
    grab: bool,
}

/// What can change the popup.
#[derive(Clone, Debug)]
enum PopupEvent {
    /// The panel window was shown for the first time.
    MainWindowShown,
    /// The panel button was pressed.
    ButtonPressed,
    /// The compositor showed the surface with this ID for the first time.
    SurfaceShown(window::Id),
    /// Escape was pressed in the window with this ID.
    Escape(window::Id),
    /// The window with this ID was closed, by the applet or by the
    /// compositor after a click outside it.
    SurfaceClosed(window::Id),
    /// A menu entry or `Back` asks for this page.
    PageChosen(Page),
    /// A link with this address was pressed.
    LinkPressed(String),
    /// The user did something on a page of the popup.
    Act(PageAct),
    /// Something that no user act makes changed one part of the opening.
    Part(PartEvent),
}

/// What the user does on a page of the popup.
#[derive(Clone, Debug)]
enum PageAct {
    DayPressed(crate::time::Date),
    BackToNow,
    HourPressed(Time),
    CardPressed(String),
    HideStatement(String),
    ShowAllAlerts,
    MarkPressed,
    MarkFocused(bool),
    /// A press outside the open note of the mark.
    OutsideNote,
    BodyScrolled(f32),
    HoursScrolled(f32),
    /// `Copy details` of the About page.
    CopyDetails,
    /// An act on the settings page.
    Settings(page::PageEvent),
}

/// What changes one part of the opening without a user act.
#[derive(Clone, Debug)]
enum PartEvent {
    /// The forecast page was computed again, after a message.
    PageComputed(Box<ForecastView>),
    /// The alerts active just before the page is computed, by ID and in
    /// the order of their cards.
    AlertsListed(Vec<String>),
    /// The current place is another one than at the last message.
    PlaceChanged,
    /// An answer of a search, a change of My places or the timer of the
    /// line after a restore, which the settings page takes on any page.
    Settings(page::PageEvent),
}

/// What the applet does after a step of the popup, in the order given.
#[derive(Clone, Debug, PartialEq)]
enum PopupEffect {
    /// The tooltip goes, so that it never covers the popup.
    TooltipGone,
    /// The surface of the new opening opens, with the pointer grab or
    /// without it.
    OpenSurface,
    /// The popup opened, whichever way, which reads the active alerts.
    PopupOpened,
    /// The surface with this ID is destroyed.
    DestroySurface(window::Id),
    /// The line that tells that the popup reached the screen.
    LogShown(Page),
    /// The line that tells the order of the forecast page's body.
    LogBody(String),
    /// The address opens, as a task of its own.
    OpenLink(String),
    /// The pressed day asks for these scrolls of the page.
    Scrolls(Scrolls),
    /// The user opened the full statement of the alert with this ID.
    StatementOpened(String),
    /// The text of the About page goes to the clipboard.
    CopyDetails,
    /// The page was computed with a pressed day that is now gone, and is
    /// computed once more without it.
    ComputeAgain,
    /// What the settings page asks for after an act on it, which the
    /// handler of that act runs.
    Settings(page::PageEffect),
}

impl Popup {
    /// The opening, while a popup is open.
    fn opening(&self) -> Option<&Opening> {
        match self {
            Popup::Open(opening) => Some(opening),
            Popup::Starting(_) | Popup::Closed => None,
        }
    }

    /// The opening, to change one part of it straight away in a test.
    #[cfg(test)]
    fn opening_mut(&mut self) -> Option<&mut Opening> {
        match self {
            Popup::Open(opening) => Some(opening),
            Popup::Starting(_) | Popup::Closed => None,
        }
    }

    /// The surface of the open popup, which the tests compare across
    /// presses and closes.
    #[cfg(test)]
    fn surface(&self) -> Option<Surface> {
        self.opening().map(|open| Surface {
            id: open.id,
            page: open.page,
            grab: open.grab,
        })
    }

    /// Moves the popup by `event`, and gives what the applet does then.
    ///
    /// An opening never meets one already open: a press or the panel
    /// window shown while a popup is open opens no second one. Escape
    /// closes the innermost thing open: a source list on the settings
    /// page, the note on the forecast page, then the text of a selected
    /// hour there, and the popup only when none of them is. A close or an Escape of another surface, such as the
    /// late close of an earlier popup, changes nothing. A change of a part
    /// is applied only while a popup is open; with none it is dropped, so
    /// that nothing done then shows in the next opening.
    fn step(&mut self, event: PopupEvent) -> Vec<PopupEffect> {
        let state = std::mem::replace(self, Popup::Closed);
        let (next, effects) = match (state, event) {
            (Popup::Starting(Some(page)), PopupEvent::MainWindowShown) => Popup::open(page, false),
            (Popup::Starting(None), PopupEvent::MainWindowShown) => (Popup::Closed, Vec::new()),
            // A press before the panel window is shown opens the popup, and
            // the page of the start option is dropped: at most one popup is
            // open.
            (Popup::Starting(_) | Popup::Closed, PopupEvent::ButtonPressed) => {
                Popup::open(Page::Forecast, true)
            }
            (Popup::Open(opening), PopupEvent::ButtonPressed) => {
                (Popup::Closed, vec![PopupEffect::DestroySurface(opening.id)])
            }
            (Popup::Open(opening), PopupEvent::Escape(id)) if id == opening.id => {
                Popup::escape(opening)
            }
            (Popup::Open(opening), PopupEvent::SurfaceClosed(id)) if id == opening.id => {
                (Popup::Closed, Vec::new())
            }
            (Popup::Open(opening), PopupEvent::SurfaceShown(id)) if id == opening.id => {
                let page = opening.page;
                (Popup::Open(opening), vec![PopupEffect::LogShown(page)])
            }
            (Popup::Open(mut opening), PopupEvent::PageChosen(page)) => {
                let effects = opening.choose(page);
                (Popup::Open(opening), effects)
            }
            (Popup::Open(opening), PopupEvent::LinkPressed(address)) => (
                Popup::Closed,
                vec![
                    PopupEffect::DestroySurface(opening.id),
                    PopupEffect::OpenLink(address),
                ],
            ),
            (Popup::Open(mut opening), PopupEvent::Act(act)) => {
                let effects = opening.act(act);
                (Popup::Open(opening), effects)
            }
            (Popup::Open(mut opening), PopupEvent::Part(part)) => {
                let effects = opening.part(part);
                (Popup::Open(opening), effects)
            }
            // The panel window shown again, and a surface shown, closed or
            // escaped that is not the open one's, change nothing.
            (
                state @ Popup::Open(_),
                PopupEvent::MainWindowShown
                | PopupEvent::SurfaceShown(_)
                | PopupEvent::Escape(_)
                | PopupEvent::SurfaceClosed(_),
            ) => (state, Vec::new()),
            // With no opening there is no part to change.
            (
                state @ (Popup::Starting(_) | Popup::Closed),
                PopupEvent::SurfaceShown(_)
                | PopupEvent::Escape(_)
                | PopupEvent::SurfaceClosed(_)
                | PopupEvent::PageChosen(_)
                | PopupEvent::LinkPressed(_)
                | PopupEvent::Act(_)
                | PopupEvent::Part(_),
            ) => (state, Vec::new()),
            (Popup::Closed, PopupEvent::MainWindowShown) => (Popup::Closed, Vec::new()),
        };
        *self = next;
        effects
    }

    /// A new opening on `page`. Each way of opening reads the alerts.
    fn open(page: Page, grab: bool) -> (Popup, Vec<PopupEffect>) {
        (
            Popup::Open(Box::new(Opening::new(page, grab))),
            vec![
                PopupEffect::TooltipGone,
                PopupEffect::OpenSurface,
                PopupEffect::PopupOpened,
            ],
        )
    }

    /// Escape in the open popup: one match on its page.
    fn escape(mut opening: Box<Opening>) -> (Popup, Vec<PopupEffect>) {
        match opening.page {
            Page::Settings if opening.settings.open_row().is_some() => {
                opening.settings.step(page::PageEvent::Escape);
            }
            Page::Forecast if opening.note.is_open() => {
                opening.note = opening.note.step(NoteEvent::Escape);
            }
            // The text of the hour is inside the popup, so it closes before
            // the popup does. Another page does not show it, and there
            // Escape closes the popup.
            Page::Forecast if opening.selection.hour.is_some() => {
                let effects = opening.step_day(SelectionEvent::HourClosed);
                return (Popup::Open(opening), effects);
            }
            Page::Forecast | Page::Settings | Page::About => {
                return (Popup::Closed, vec![PopupEffect::DestroySurface(opening.id)]);
            }
        }
        (Popup::Open(opening), Vec::new())
    }
}

impl Opening {
    /// The page `page` is chosen. Leaving the settings page drops what was
    /// left open there; coming to it empties the coordinates field and its
    /// message; coming back to the forecast page puts its scrolls back.
    fn choose(&mut self, page: Page) -> Vec<PopupEffect> {
        if page == self.page {
            // No page has a button for itself, so this is a late message,
            // which must not empty the coordinates field.
            return Vec::new();
        }
        let left = std::mem::replace(&mut self.page, page);
        // The mark is on the forecast page alone, so its note goes with the
        // page and starts anew when the user comes back to it.
        self.note = MarkNote::START;
        if left == Page::Settings {
            self.settings.step(page::PageEvent::Left);
        }
        match page {
            Page::Settings => {
                self.settings.step(page::PageEvent::Shown);
                Vec::new()
            }
            Page::Forecast => self.step_day(SelectionEvent::PageReturned),
            Page::About => Vec::new(),
        }
    }

    fn step_day(&mut self, event: SelectionEvent) -> Vec<PopupEffect> {
        let (next, scrolls) = self.selection.step(event, &self.row(), &self.strip());
        self.selection = next;
        vec![PopupEffect::Scrolls(scrolls)]
    }

    /// Moves the note under the mark by an act of the user.
    fn step_note(&mut self, event: NoteEvent) {
        self.note = self.note.step(event);
    }

    /// Moves the alert cards by a press of the user. A press that expands
    /// a card opens its alert's statement.
    fn step_cards(&mut self, event: popup::CardsEvent) -> Vec<PopupEffect> {
        let (cards, opened) = self.cards.step(event);
        self.cards = cards;
        opened
            .map(PopupEffect::StatementOpened)
            .into_iter()
            .collect()
    }

    fn act(&mut self, act: PageAct) -> Vec<PopupEffect> {
        // The days, the strip, the cards, the mark and the body are drawn
        // on the forecast page alone, so an act of one of them that
        // arrives while another page is shown was made before the change
        // of page. It changes nothing, so that the forecast page comes
        // back with the day and the offset it had when it was left.
        let of_forecast = !matches!(act, PageAct::Settings(_) | PageAct::CopyDetails);
        if of_forecast && self.page != Page::Forecast {
            return Vec::new();
        }
        match act {
            // A press is checked against the row of the page last
            // computed, which drops a press on a column that is gone.
            PageAct::DayPressed(date) => return self.step_day(SelectionEvent::ColumnPressed(date)),
            PageAct::BackToNow => return self.step_day(SelectionEvent::BackToNow),
            PageAct::HourPressed(start) => {
                return self.step_day(SelectionEvent::HourPressed(start));
            }
            PageAct::CardPressed(id) => return self.step_cards(popup::CardsEvent::CardPressed(id)),
            PageAct::HideStatement(id) => {
                return self.step_cards(popup::CardsEvent::HidePressed(id));
            }
            PageAct::ShowAllAlerts => return self.step_cards(popup::CardsEvent::LinePressed),
            PageAct::MarkPressed => self.step_note(NoteEvent::Pressed),
            PageAct::MarkFocused(focused) => self.step_note(NoteEvent::FocusSeen(focused)),
            PageAct::OutsideNote => self.step_note(NoteEvent::PressedOutside),
            PageAct::BodyScrolled(offset) => self.body_offset = offset,
            PageAct::HoursScrolled(offset) => self.hours_offset = offset,
            // The copy changes nothing of the opening; it only writes the
            // text of the About page to the clipboard.
            PageAct::CopyDetails => return vec![PopupEffect::CopyDetails],
            // Only the settings page draws its widgets, so an act of it
            // that arrives while another page is shown was sent before the
            // change of page, and changes nothing: no field, no part and no
            // setting.
            PageAct::Settings(event) => {
                if self.page == Page::Settings {
                    return self.step_settings(event);
                }
            }
        }
        Vec::new()
    }

    fn step_settings(&mut self, event: page::PageEvent) -> Vec<PopupEffect> {
        self.settings
            .step(event)
            .into_iter()
            .map(PopupEffect::Settings)
            .collect()
    }

    fn part(&mut self, part: PartEvent) -> Vec<PopupEffect> {
        match part {
            PartEvent::PageComputed(page) => return self.computed(page),
            // On any page, so that the cards the forecast page shows when it
            // comes back are those of the alerts still active.
            PartEvent::AlertsListed(ids) => {
                self.cards = self.cards.step(popup::CardsEvent::ListComputed(ids)).0;
            }
            // The words of the note belong to the place they were opened
            // on, and the new place's note opens only when the user asks.
            PartEvent::PlaceChanged => self.note = self.note.step(NoteEvent::PlaceChanged),
            // On any page, so that the answer of a search sent before the
            // settings page was left is there when the page comes back.
            // Leaving the page closes the source list and puts the row of
            // Restore Defaults back at rest, so their late events change
            // nothing while another page is shown.
            PartEvent::Settings(event) => {
                // Only these three reach the page with no user act. A user
                // act carried here would skip the check of the page that
                // `act` makes, and change the page while another is shown.
                debug_assert!(
                    matches!(
                        event,
                        page::PageEvent::SearchAnswered(..)
                            | page::PageEvent::LineShown
                            | page::PageEvent::PlacesChanged(_)
                    ),
                    "a user act was sent as a part event: {event:?}"
                );
                return self.step_settings(event);
            }
        }
        Vec::new()
    }

    /// The forecast page was computed again. The pressed day and the
    /// selected hour read its row and its strip first: once midnight has
    /// made the day today, or a new forecast has no column for it, it is
    /// gone for good, and so is an hour that the strip no longer has. The
    /// page is then computed once more without them before anything else
    /// reads it.
    fn computed(&mut self, page: Box<ForecastView>) -> Vec<PopupEffect> {
        let (row, strip) = (page.row(), page.strip());
        self.forecast = Some(*page);
        let (next, scrolls) = self
            .selection
            .step(SelectionEvent::RowComputed, &row, &strip);
        if next != self.selection {
            self.selection = next;
            return vec![PopupEffect::Scrolls(scrolls), PopupEffect::ComputeAgain];
        }
        let Some(page) = &self.forecast else {
            return Vec::new();
        };
        // A note whose mark is gone, because the place now gets alerts,
        // closes, so that a later mark does not come back with its note
        // already open.
        if page.alerts.unsupported.is_none() {
            self.note = self.note.step(NoteEvent::MarkGone);
        }
        let body = forecast::body_line(page);
        if self.logged_body.as_ref() == Some(&body) {
            return Vec::new();
        }
        self.logged_body = Some(body.clone());
        vec![PopupEffect::LogBody(body)]
    }
}

/// The note under the mark of a place that gets no alerts: whether it is
/// open, what opened it, and whether the mark had the keyboard focus when
/// its watch last looked. `focused` is that last part, which `ByFocus` and
/// `ByBoth` always have.
///
/// The focus and a press are kept apart. Enter on a focused mark is a
/// press, and with one flag for both it would close the note that the
/// focus had just opened, so the user who reached the mark by keyboard
/// could never keep its words on screen. Here the first press keeps the
/// note open, and only a second press closes it.
///
/// The focus is kept here, not in the watch, so that a note closed while
/// the focus stays on the mark stays closed: the watch reports a look only
/// when it differs from `focused`, and every close but the loss of the
/// focus keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MarkNote {
    /// The note is not shown.
    Closed { focused: bool },
    /// A press on the mark opened the note.
    ByPress { focused: bool },
    /// The focus came to the mark and opened the note, with no press since.
    ByFocus,
    /// The focus and a press both opened the note, in either order; the
    /// next press closes it.
    ByBoth,
}

/// What can change the note under the mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoteEvent {
    /// A press on the mark, or Enter or Space while it has the focus.
    Pressed,
    /// The mark's watch found the focus on the mark (true) or not, at a
    /// look that differs from what the note holds.
    FocusSeen(bool),
    /// A press outside the open note.
    PressedOutside,
    /// Escape while the note is open.
    Escape,
    /// The current place is not the one of the message before.
    PlaceChanged,
    /// The forecast page just computed has no mark.
    MarkGone,
}

impl MarkNote {
    /// The note at each new opening and each time the forecast page is
    /// shown again: closed, with a mark that has no focus yet.
    const START: MarkNote = MarkNote::Closed { focused: false };

    fn is_open(self) -> bool {
        !matches!(self, MarkNote::Closed { .. })
    }

    /// Whether the mark had the focus at the watch's last look, which the
    /// view hands to the watch.
    fn focused(self) -> bool {
        match self {
            MarkNote::Closed { focused } | MarkNote::ByPress { focused } => focused,
            MarkNote::ByFocus | MarkNote::ByBoth => true,
        }
    }

    /// The note after `event`.
    fn step(self, event: NoteEvent) -> MarkNote {
        use MarkNote::{ByBoth, ByFocus, ByPress, Closed};
        match (self, event) {
            (Closed { focused }, NoteEvent::Pressed) => ByPress { focused },
            // Enter on a mark that the focus opened keeps its words on
            // screen.
            (ByFocus, NoteEvent::Pressed) => ByBoth,
            (ByPress { focused }, NoteEvent::Pressed) => Closed { focused },
            (ByBoth, NoteEvent::Pressed) => Closed { focused: true },
            (Closed { focused: false }, NoteEvent::FocusSeen(true)) => ByFocus,
            (ByPress { focused: false }, NoteEvent::FocusSeen(true)) => ByBoth,
            // The focus was already on the mark, so a note that was closed
            // while it stayed there stays closed.
            (note, NoteEvent::FocusSeen(true)) => note,
            (note, NoteEvent::FocusSeen(false)) if note.focused() => Closed { focused: false },
            // A click that brought no focus left nothing to lose, and the
            // note it opened stays until the user reads it.
            (note, NoteEvent::FocusSeen(false)) => note,
            // These close the note and keep the focus as it was, so that the
            // next look, which still finds the focus, does not open it again.
            (note, NoteEvent::PressedOutside | NoteEvent::Escape | NoteEvent::PlaceChanged) => {
                Closed {
                    focused: note.focused(),
                }
            }
            // A mark that is not drawn has no focus; when one comes back, the
            // focus that reaches it opens its note.
            (_, NoteEvent::MarkGone) => MarkNote::START,
        }
    }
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
    /// This binary's version and package value, both fixed when it was
    /// built.
    const THIS: Build = Build {
        version: env!("CARGO_PKG_VERSION"),
        package: crate::package::VALUE,
    };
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
    /// The scrolls that the pressed day asked for during the message being
    /// handled. They run once the page is computed again after it, since
    /// the strip of a newly pressed day opens at a column of the new page.
    day_scrolls: Vec<Scrolls>,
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

/// The cycle of the blink of the alert mark. Only `step` changes it, after
/// each message of the update, at the update's reading of the wall clock.
/// The timer of the blink and the frame that the button shows are both
/// read from it, so the view never starts or moves a cycle of its own: one
/// started there would have no timer and be replaced at the next message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BlinkCycle {
    /// The mark did not blink after the last message: no cycle and no
    /// timer.
    #[default]
    Off,
    /// The mark blinks with frames of `seconds` each. The frame that the
    /// blink is set to show, the large "!" or the badged icon, shows in the
    /// first period from `since`, the plain one in the next, and so on, so
    /// that a new alert shows its "!" at once. `since` is a
    /// reading of the wall clock in milliseconds so that each frame shows
    /// for its whole period: in whole seconds, a frame of a blink of 1 s
    /// could change early at any redraw, or show for 2 s.
    Blinking { since: i64, seconds: i64 },
}

/// What the alert mark does after a message, as the update sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlinkEvent {
    /// The mark blinks with frames of `seconds` each; `at` is the update's
    /// reading of the wall clock in milliseconds.
    Blinks { seconds: i64, at: i64 },
    /// The mark has no frames, or shows them steady or plain.
    DoesNotBlink,
}

impl BlinkCycle {
    /// The cycle after a message. A blink of the same period goes on where
    /// it is, also when the icon or the level changed, so that the frames
    /// keep their period through the tick and every other message; a change
    /// of what the blink shows keeps it too. A new blink, or one of another
    /// period, starts with its "!" at the reading, so that the frames of
    /// the new period are not cut at the old one's edges. A mark that no
    /// longer blinks ends the cycle, so that a later blink starts again
    /// from its "!".
    pub(crate) fn step(self, event: BlinkEvent) -> BlinkCycle {
        match (self, event) {
            (BlinkCycle::Blinking { seconds, .. }, BlinkEvent::Blinks { seconds: now, .. })
                if now == seconds =>
            {
                self
            }
            (_, BlinkEvent::Blinks { seconds, at }) => BlinkCycle::Blinking { since: at, seconds },
            (_, BlinkEvent::DoesNotBlink) => BlinkCycle::Off,
        }
    }

    /// The period in seconds of the timer of the blink. There is a timer
    /// only while the mark blinks, so that the applet is not woken with
    /// nothing to blink.
    fn timer(&self) -> Option<i64> {
        match *self {
            BlinkCycle::Off => None,
            BlinkCycle::Blinking { seconds, .. } => Some(seconds),
        }
    }

    /// The frame that the button shows for a mark of `frames` whose blink
    /// alternates the weather icon with the frame that `icon` names, at
    /// `millis`, the view's own reading of the wall clock in milliseconds.
    /// The choice changes only the blink: a steady mark is the badged icon
    /// in both, so that once the user has read the alerts the panel shows
    /// the weather again, with the small badge.
    pub(crate) fn frame(&self, frames: Option<Frames>, icon: AlertIcon, millis: i64) -> Frame {
        let blinked = match icon {
            AlertIcon::Large => Frame::Large,
            AlertIcon::Badge => Frame::Badged,
        };
        match (frames, *self) {
            (None | Some(Frames::Plain), _) => Frame::Plain,
            (Some(Frames::Steady), _) => Frame::Badged,
            // The mark began to blink after the update's reading of the
            // clock: the frame of the choice, the first of every cycle,
            // until the next message starts the cycle and its timer.
            (Some(Frames::Blink), BlinkCycle::Off) => blinked,
            // A reading before `since`, after the wall clock was set back,
            // counts no whole period and shows the frame of the choice.
            // Counted backward, the periods would show the plain frame for
            // half of that time, and an alert's "!" could be hidden at once.
            (Some(Frames::Blink), BlinkCycle::Blinking { since, seconds }) => {
                let span = millis.saturating_sub(since).max(0);
                let periods = span / seconds.max(1).saturating_mul(1000);
                if periods.rem_euclid(2) == 0 {
                    blinked
                } else {
                    Frame::Plain
                }
            }
        }
    }
}

/// The timer of a blink whose frames show for `seconds` each. Two timers
/// of the same period are the same subscription, so a view that keeps the
/// period keeps the running timer; another period is a new timer.
fn blink_timer(seconds: i64) -> Subscription<Message> {
    let period = Duration::from_secs(u64::try_from(seconds).unwrap_or(1).max(1));
    cosmic::iced::time::every(period).map(|_| Message::Blink)
}

/// Which of the three frames of the icon the button shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Frame {
    /// The weather icon as it is.
    Plain,
    /// The weather icon with the alert badge.
    Badged,
    /// A large "!" alone, in place of the weather icon. The small badge
    /// proved too hard to see at a glance, so by default a new alert
    /// blinks this frame; the badge stays for the steady mark.
    Large,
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
        let scrolls = std::mem::take(&mut self.day_scrolls);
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
            build: Build::THIS,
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
            day_scrolls: Vec::new(),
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
                PopupEffect::Scrolls(scrolls) => self.day_scrolls.push(scrolls),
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

/// The panel button for the panel sizes `metrics`: its content, centred,
/// inside the paddings, pressed to open or close the popup.
fn panel_button(
    anchor: Anchor,
    metrics: Metrics,
    shown: &view::Panel,
    marked: Option<widget::icon::Handle>,
) -> widget::Button<'static, Message> {
    let drawn = drawn_metrics(metrics, shown, marked.is_some());
    let content = button_content(applet_window::layout(anchor), drawn, shown, marked);
    let (horizontal, vertical) = applet_window::button_padding(anchor, drawn);
    widget::button::custom(
        widget::container(content)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .padding([vertical, horizontal])
    .class(button_class())
    // The popup toggles on the press, not on the release.
    .on_press_down_with_rectangle(|_, bounds| Message::Pressed(bounds))
}

/// The icon size and paddings that the button is drawn with. A weather
/// file, plain or in its frame with the alert badge, has an empty margin
/// round its drawing, so it is drawn past the icon box and takes that room
/// from the paddings; the large "!" is drawn the same way, so that it
/// stands as tall as it can. The theme's symbolic warning icon fills its
/// box as it is, so it keeps the box and the paddings. Either way the
/// button has the same size, and a mark that blinks on the warning icon
/// does not make the button jump.
fn drawn_metrics(metrics: Metrics, shown: &view::Panel, marked: bool) -> Metrics {
    match (marked, shown.icon) {
        (true, _) | (false, view::Icon::File(_)) => metrics.for_weather_file(),
        (false, view::Icon::Theme(_)) => metrics,
    }
}

/// What the panel button holds: the weather icon and the text, `SPACING`
/// apart. On a panel along the top or bottom they stand in a row; on a
/// panel at the side, in a column, the text under the icon. An active alert
/// adds no part: with `marked`, the weather icon is drawn from that handle,
/// its frame with the alert badge or the large "!" of an alert, at the same
/// size, so the button keeps its size and its layout.
fn button_content(
    layout: Layout,
    metrics: Metrics,
    shown: &view::Panel,
    marked: Option<widget::icon::Handle>,
) -> Element<'static, Message> {
    let weather_icon: Element<'static, Message> = match (marked, shown.icon) {
        (Some(handle), _) => widget::icon::icon(handle).size(metrics.icon).into(),
        (None, view::Icon::File(name)) => file_icon(name, metrics.icon),
        (None, view::Icon::Theme(name)) => widget::icon::from_name(name)
            .symbolic(true)
            .size(metrics.icon)
            .icon()
            .class(on_background_icon())
            .into(),
    };
    let items: Vec<Element<'static, Message>> = vec![
        weather_icon,
        styled_text(metrics.text, shown.text.clone()).into(),
    ];
    match layout {
        Layout::Row => widget::row::with_children(items)
            .spacing(SPACING)
            .align_y(Alignment::Center)
            .into(),
        Layout::Column => widget::column::with_children(items)
            .spacing(SPACING)
            .align_x(Alignment::Center)
            .into(),
    }
}

/// One of sundog's icon files at `size` pixels, from the bytes built into
/// the binary. It is drawn as a colour icon, with no colour of the theme
/// laid over it, so that its own colours stay on a light and a dark panel.
fn file_icon(name: &'static str, size: u16) -> Element<'static, Message> {
    widget::icon::icon(widget::icon::from_svg_bytes(icon_bytes(name)))
        .size(size)
        .into()
}

/// The bytes of the built-in icon file `name`, or none for a name that is
/// not built in. Every name the view gives is one of the built-in files,
/// which a test checks; an empty image is still better than a panic in the
/// panel.
fn icon_bytes(name: &str) -> &'static [u8] {
    crate::icons::bytes(name).unwrap_or_default()
}

/// The text of the button in the style that fits the panel's size.
fn styled_text(style: TextStyle, text: String) -> widget::Text<'static, cosmic::Theme> {
    match style {
        TextStyle::Body => widget::text::body(text),
        TextStyle::Title4 => widget::text::title4(text),
        TextStyle::Title3 => widget::text::title3(text),
        TextStyle::Title2 => widget::text::title2(text),
    }
}

/// Symbolic icons take the theme's colour for content on the background, as
/// the text does, so that both stay readable on a dark or light panel.
fn on_background_icon() -> theme::Svg {
    theme::Svg::Custom(Rc::new(|theme: &cosmic::Theme| {
        cosmic::iced::widget::svg::Style {
            color: Some(on_background(theme)),
        }
    }))
}

/// The theme's colour for content on the background, which the button's
/// text and icons are drawn in.
fn on_background(theme: &cosmic::Theme) -> Color {
    theme.cosmic().background(theme.transparent).on.into()
}

mod about_ui;
mod alerts;
mod body_scroll;
mod buttons;
mod fit;
mod forecast;
mod hours;
mod measure;
mod settings_ui;
mod spacing;
mod watch;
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
mod tests {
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
    use std::time::Instant;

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

    // With a transport whose requests never end, a round is started and
    // then the clocks tick, the wake-up comes, the unit changes and the
    // panel is drawn: each update and each view returns within 100 ms,
    // since the round runs on a thread of its own and the messages change
    // memory only. The applet runs on a thread of its own here, so that a
    // view or update that waits on the round fails the test instead of
    // hanging it.
    #[test]
    fn update_and_view_return_at_once_while_a_request_hangs() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let provider = Arc::new(Almanac::new(Arc::new(Silent)));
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
            let mut longest = Duration::ZERO;
            for message in messages {
                let start = Instant::now();
                applet.send(message);
                let _ = applet.view();
                longest = longest.max(start.elapsed());
            }
            sender.send(longest).unwrap();
        });
        let longest = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("update or view waited on the round");
        assert!(longest < Duration::from_millis(100), "{longest:?}");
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
        fn collect(
            node: &cosmic::iced::core::layout::Node,
            x: f32,
            y: f32,
            out: &mut Vec<Rectangle>,
        ) {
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
        let list =
            crate::provider::sample_alerts_v02("alerts/live/ocean-shores-several.json", fetched);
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
        let (icon, text, line, shown_place, card, warning_line, current) =
            forecast_views(&applet, now);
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
        let (_, text, line, shown_place, card, warning_line, current) =
            forecast_views(&applet, now);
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
}
