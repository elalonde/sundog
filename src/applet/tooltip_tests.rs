//! Tests of the panel button's tooltip against the popup: the applet waits
//! a short delay before the tooltip shows, and a press in that time opens
//! the popup, which the tooltip must not cover.

use super::tests::{button, denver_applet};
use super::*;
use cosmic::Application;
use cosmic::surface::Action as SurfaceAction;

/// An action that opens the tooltip's surface, as the widget hands it to
/// the applet when the pointer comes onto the button.
fn create() -> SurfaceAction<Message> {
    cosmic::surface::action::app_popup::<Sundog>(
        |_| cosmic::surface::action::LiveSettings::default(),
        |_| {
            applet_window::tooltip_settings(
                crate::panel::Anchor::Bottom,
                window::Id::RESERVED,
                *TOOLTIP_WINDOW,
                button(),
            )
        },
        None,
    )
}

/// What `task` gives when it runs, as the toolkit would run it after an
/// update: the messages for the applet, and the surface actions that the
/// toolkit carries out itself.
fn outputs(task: Task<Message>) -> (Vec<Message>, Vec<SurfaceAction<Message>>) {
    use cosmic::iced::futures::StreamExt;

    let Some(stream) = cosmic::iced::runtime::task::into_stream(task) else {
        return (Vec::new(), Vec::new());
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let actions: Vec<_> = runtime.block_on(stream.collect());
    let mut messages = Vec::new();
    let mut surfaces = Vec::new();
    for action in actions {
        match action {
            cosmic::iced::runtime::Action::Output(cosmic::Action::App(message)) => {
                messages.push(message);
            }
            cosmic::iced::runtime::Action::Output(cosmic::Action::Surface(action)) => {
                surfaces.push(action);
            }
            _ => {}
        }
    }
    (messages, surfaces)
}

/// How many of `surfaces` open a popup.
fn opens(surfaces: &[SurfaceAction<Message>]) -> usize {
    surfaces
        .iter()
        .filter(|a| matches!(a, SurfaceAction::AppPopup(..)))
        .count()
}

/// How many of `surfaces` close the tooltip's surface.
fn closes(surfaces: &[SurfaceAction<Message>]) -> usize {
    surfaces
        .iter()
        .filter(|a| matches!(a, SurfaceAction::DestroyPopup(id) if *id == *TOOLTIP_WINDOW))
        .count()
}

/// The pointer comes onto the button of `applet`, and the delay that this
/// starts ends. Gives what the end of the delay hands to the toolkit.
fn rest_on_button(applet: &mut Sundog) -> Vec<SurfaceAction<Message>> {
    let (back, surfaces) = outputs(applet.update(Message::TooltipEntered(create())));
    assert!(surfaces.is_empty(), "the tooltip opens before its delay");
    assert_eq!(back.len(), 1, "the pointer starts one delay");
    let delay_end = back.into_iter().next().unwrap();
    assert!(matches!(delay_end, Message::TooltipDelayEnded(..)));
    outputs(applet.update(delay_end)).1
}

// With the popup closed, the pointer that rests on the button opens the
// tooltip once the delay ends, and the pointer that leaves closes it.
// With the tooltip shown, a press opens the popup and closes the tooltip
// in the same update. While the popup is open, the pointer that leaves
// and comes back starts no delay and opens nothing, and a delay end that
// arrives then opens nothing either.
#[test]
fn only_the_close_of_the_tooltip_passes_while_the_popup_is_open() {
    let (mut applet, _) = denver_applet();
    assert_eq!(opens(&rest_on_button(&mut applet)), 1, "closed: show");
    let (_, left) = outputs(applet.update(Message::TooltipLeft));
    assert_eq!(closes(&left), 1, "closed: leave");

    assert_eq!(opens(&rest_on_button(&mut applet)), 1, "closed: show again");
    let (_, pressed) = outputs(applet.update(Message::Pressed(button())));
    assert!(applet.popup.opening().is_some());
    assert_eq!(closes(&pressed), 1, "the press closes the tooltip");

    let _ = applet.update(Message::TooltipLeft);
    let (back, surfaces) = outputs(applet.update(Message::TooltipEntered(create())));
    assert!(
        back.is_empty() && surfaces.is_empty(),
        "open: the pointer comes"
    );
    let number = applet.hint.delays;
    let (_, late) = outputs(applet.update(Message::TooltipDelayEnded(number, create())));
    assert_eq!(opens(&late), 0, "open: a delay end");
    assert_eq!(applet.hint.state, HintState::KeptAway);
}

// The pointer rests on the button, and the tooltip's delay starts while
// the popup is closed. The delay ends with a message to the applet. With
// no press in that time, that message opens the tooltip. With a press
// before the delay ends, the popup is open when the message comes, and
// the tooltip does not open.
#[test]
fn a_tooltip_whose_delay_ends_after_a_press_does_not_open() {
    for pressed in [false, true] {
        let (mut applet, _) = denver_applet();
        let (back, _) = outputs(applet.update(Message::TooltipEntered(create())));
        assert_eq!(
            back.len(),
            1,
            "pressed {pressed}: the delay gives no message"
        );
        if pressed {
            applet.send(Message::Pressed(button()));
            assert!(applet.popup.opening().is_some());
        }
        let message = back.into_iter().next().unwrap();
        assert!(matches!(message, Message::TooltipDelayEnded(..)));
        let (_, surfaces) = outputs(applet.update(message));
        assert_eq!(opens(&surfaces), usize::from(!pressed), "pressed {pressed}");
    }
}

/// A tooltip at `state`, whose last delay had the number 2.
fn hint(state: HintState) -> Hint {
    Hint { state, delays: 2 }
}

// Every state of the tooltip meets every event, with the popup closed and
// open, and goes where the table says with the effect it names. The delay
// with the number 2 is the last one; the number 1 is an older delay.
// Whatever the step, the tooltip never comes to show while the popup is
// open.
#[test]
fn the_tooltip_moves_as_its_table_says() {
    use HintEffect::{Hide, Show, StartDelay};
    use HintEvent::{DelayEnded, PointerEntered, PointerLeft, PopupOpened};
    use HintState::{Away, KeptAway, Shown, Waiting};

    let states = [Away, Waiting(2), Shown, KeptAway];
    let events = [
        PointerEntered("open"),
        DelayEnded(2, "open"),
        DelayEnded(1, "open"),
        PointerLeft,
        PopupOpened,
    ];
    let mut rows = 0;
    for state in states {
        for event in &events {
            for popup_open in [false, true] {
                let mut moved = hint(state);
                let effect = moved.step(event.clone(), popup_open);
                let expected = match (state, event) {
                    (Away, PointerEntered(_)) if popup_open => (KeptAway, None),
                    (Away, PointerEntered(_)) => (Waiting(3), Some(StartDelay(3, "open"))),
                    (Waiting(2), DelayEnded(2, _)) if popup_open => (KeptAway, None),
                    (Waiting(2), DelayEnded(2, _)) => (Shown, Some(Show("open"))),
                    (Shown, PointerLeft) => (Away, Some(Hide)),
                    (Shown, PopupOpened) => (KeptAway, Some(Hide)),
                    (_, PointerLeft) => (Away, None),
                    _ => (state, None),
                };
                let case = format!("{state:?}, {event:?}, popup open {popup_open}");
                assert_eq!((moved.state, effect.clone()), expected, "{case}");
                if popup_open && state != Shown {
                    assert_ne!(moved.state, Shown, "{case}");
                    assert!(!matches!(effect, Some(Show(_))), "{case}");
                }
                rows += 1;
            }
        }
    }
    assert_eq!(rows, 40);
}

// The pointer comes onto the button, leaves it and comes back before the
// first delay ends. The end of that first delay shows no tooltip, since
// the pointer has not rested for a whole delay since it came back; the
// end of the second delay shows it.
#[test]
fn the_end_of_an_older_delay_does_not_show_the_tooltip() {
    let mut tooltip = Hint::default();
    assert_eq!(
        tooltip.step(HintEvent::PointerEntered("open"), false),
        Some(HintEffect::StartDelay(1, "open"))
    );
    assert_eq!(tooltip.step(HintEvent::<&str>::PointerLeft, false), None);
    assert_eq!(
        tooltip.step(HintEvent::PointerEntered("open"), false),
        Some(HintEffect::StartDelay(2, "open"))
    );
    assert_eq!(tooltip.step(HintEvent::DelayEnded(1, "open"), false), None);
    assert_eq!(tooltip.state, HintState::Waiting(2));
    assert_eq!(
        tooltip.step(HintEvent::DelayEnded(2, "open"), false),
        Some(HintEffect::Show("open"))
    );
}
