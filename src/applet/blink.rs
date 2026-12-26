//! The blink of the alert mark on the panel button: its cycle, the timer
//! that moves it, and which frame of the icon the button shows at each
//! moment of the cycle.

use std::time::Duration;

use cosmic::iced::Subscription;

use super::Message;
use crate::config::AlertIcon;
use crate::view::Frames;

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
    pub(super) fn timer(&self) -> Option<i64> {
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
pub(super) fn blink_timer(seconds: i64) -> Subscription<Message> {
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
