//! The state of the forecast popup: whether it is open, what one opening
//! of it holds, and the step functions that the applet's update calls with
//! each event of the popup and of the note under the alert mark.

use cosmic::iced::window;

use super::forecast;
use crate::popup::{self, ForecastView, Page, Scrolls, Selection, SelectionEvent};
use crate::settings::{self as page, SettingsPage};
use crate::time::Time;

/// Whether the popup is open, and what lives for one opening of it.
///
/// Only `step` changes it. Everything that belongs to one opening is held
/// by `Open` alone, so that a close drops it whole and the next opening
/// starts from nothing kept. Kept in separate fields instead, each reset
/// in part at an open or a close, a text typed while no popup was open
/// showed in the next one, and a press before the panel window was shown
/// opened a second popup over the first.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Popup {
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
pub(super) struct Opening {
    pub(super) id: window::Id,
    /// Whether it took the pointer grab, which only a press can give.
    pub(super) grab: bool,
    pub(super) page: Page,
    /// The note under the mark of a place that gets no alerts, which opens
    /// after a press on the mark or while the mark has the keyboard focus,
    /// for a user who cannot hover to see its tooltip.
    pub(super) note: MarkNote,
    /// The settings page's typed texts, last search and open list. They
    /// stay through a change of page within the opening.
    pub(super) settings: SettingsPage,
    /// Whether the line of the hidden alert cards was pressed, and which
    /// card is hidden, collapsed or expanded. It holds through a change of
    /// page and ends with the opening.
    pub(super) cards: popup::AlertCards,
    /// The pressed day of the row of days, and the start of the selected
    /// hour of the hours strip, whose text opens under the hours card. They
    /// are one value, so that they change together, through
    /// `Selection::step`: in `step_selection`, and in `computed` when a new
    /// page no longer has the day or the hour.
    pub(super) selection: Selection,
    /// Where the body of the forecast page stands, as its scrollable last
    /// reported it. The page is built anew when it comes back from another
    /// page, and is put back here.
    pub(super) body_offset: f32,
    /// Where the strip of the hours stands, as it last reported it, which
    /// places the point of the selected hour's card under its column.
    pub(super) hours_offset: f32,
    /// The forecast page, computed when the popup opens and again after
    /// each message, so that its age, its `Now` row and the hours that
    /// ended follow the clock, the forecast and the settings without a
    /// reopening. None until the first computation.
    pub(super) forecast: Option<ForecastView>,
    /// The order of the forecast page's body as last logged, so that each
    /// change is logged once.
    pub(super) logged_body: Option<String>,
}

impl Opening {
    /// A new opening on `page`, with every part in its start state: the
    /// note closed, the settings page empty, every card collapsed with the
    /// line of the others in place, no day pressed, no hour selected and
    /// the body at its top. Its forecast page is computed from the inputs of the moment,
    /// never kept from an earlier opening.
    pub(super) fn new(page: Page, grab: bool) -> Opening {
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
pub(super) struct Surface {
    pub(super) id: window::Id,
    pub(super) page: Page,
    pub(super) grab: bool,
}

/// What can change the popup.
#[derive(Clone, Debug)]
pub(super) enum PopupEvent {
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
pub(super) enum PageAct {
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
pub(super) enum PartEvent {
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
pub(super) enum PopupEffect {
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
    /// A change of the pressed day or of the selected hour asks for these
    /// scrolls of the page.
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
    pub(super) fn opening(&self) -> Option<&Opening> {
        match self {
            Popup::Open(opening) => Some(opening),
            Popup::Starting(_) | Popup::Closed => None,
        }
    }

    /// The opening, to change one part of it straight away in a test.
    #[cfg(test)]
    pub(super) fn opening_mut(&mut self) -> Option<&mut Opening> {
        match self {
            Popup::Open(opening) => Some(opening),
            Popup::Starting(_) | Popup::Closed => None,
        }
    }

    /// The surface of the open popup, which the tests compare across
    /// presses and closes.
    #[cfg(test)]
    pub(super) fn surface(&self) -> Option<Surface> {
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
    pub(super) fn step(&mut self, event: PopupEvent) -> Vec<PopupEffect> {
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
                let effects = opening.step_selection(SelectionEvent::HourClosed);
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
            Page::Forecast => self.step_selection(SelectionEvent::PageReturned),
            Page::About => Vec::new(),
        }
    }

    fn step_selection(&mut self, event: SelectionEvent) -> Vec<PopupEffect> {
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
            PageAct::DayPressed(date) => {
                return self.step_selection(SelectionEvent::ColumnPressed(date));
            }
            PageAct::BackToNow => return self.step_selection(SelectionEvent::BackToNow),
            PageAct::HourPressed(start) => {
                return self.step_selection(SelectionEvent::HourPressed(start));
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
pub(super) enum MarkNote {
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
pub(super) enum NoteEvent {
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
    pub(super) const START: MarkNote = MarkNote::Closed { focused: false };

    pub(super) fn is_open(self) -> bool {
        !matches!(self, MarkNote::Closed { .. })
    }

    /// Whether the mark had the focus at the watch's last look, which the
    /// view hands to the watch.
    pub(super) fn focused(self) -> bool {
        match self {
            MarkNote::Closed { focused } | MarkNote::ByPress { focused } => focused,
            MarkNote::ByFocus | MarkNote::ByBoth => true,
        }
    }

    /// The note after `event`.
    pub(super) fn step(self, event: NoteEvent) -> MarkNote {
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
