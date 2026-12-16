//! Input the UIKit shell injects on winit's behalf: the window-level touch
//! bridge iOS 17/18 needs, and IME commits from the shell's text view.
//!
//! The keyboard and the mouse are not here: UIKit's `UIPress`/`UIKey` presses
//! are the keyboard (see `view.rs` and `hardware_keyboard.rs`) and GameController
//! mouse handlers are the mouse (see `hardware_mouse.rs`), as Horizon PE has them.
use objc2_foundation::MainThreadMarker;

use super::app_state::{self, EventWrapper};
use super::DEVICE_ID;
use crate::dpi::PhysicalPosition;
use crate::event::{
    DeviceEvent, ElementState, Event, Ime, KeyEvent, MouseButton, MouseScrollDelta, Touch,
    TouchPhase, WindowEvent,
};
use crate::platform_impl::KeyEventExtra;

/// A touch the shell's window-level forwarder took over: id, phase (0 started,
/// 1 moved, 2 ended, 3 cancelled) and physical pixels. Used when iOS 17/18
/// does not deliver touches to the winit view itself.
pub(crate) fn send_touch(id: u64, phase: u8, x: f64, y: f64) {
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("Horizon: shell touch dropped (off the main thread)");
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        eprintln!("Horizon: shell touch dropped (no key window)");
        return;
    };
    let phase = match phase {
        0 => TouchPhase::Started,
        1 => TouchPhase::Moved,
        2 => TouchPhase::Ended,
        _ => TouchPhase::Cancelled,
    };
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::Touch(Touch {
                device_id: DEVICE_ID,
                phase,
                location: PhysicalPosition::new(x, y),
                force: None,
                id,
            }),
        }),
    );
}

/// Committed text from the shell's IME view: the same `WindowEvent::Ime` a
/// desktop input method sends, so the game routes it through `ime_commit`.
pub(crate) fn send_ime_commit(text: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        return;
    };
    if text.is_empty() {
        return;
    }
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::Ime(Ime::Commit(text.to_owned())),
        }),
    );
}

/// The two keys the shell's text view sends as itself rather than as committed
/// text: Enter ends a line and Backspace deletes a character, and the game's
/// screens answer them by key code. The physical and logical keys come from the
/// same table the hardware keyboard uses, so a screen sees one kind of event
/// whichever keyboard typed. Anything else is text, and travels as
/// [`send_ime_commit`].
pub(crate) fn send_ime_key(usage: u16, pressed: bool) {
    if !matches!(usage, 0x28 | 0x2a) {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        return;
    };
    let physical_key = super::hardware_keyboard::physical_key(usize::from(usage));
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::KeyboardInput {
                device_id: DEVICE_ID,
                event: KeyEvent {
                    physical_key,
                    logical_key: super::hardware_keyboard::logical_key(physical_key, ""),
                    text: None,
                    location: super::hardware_keyboard::location(physical_key),
                    state: if pressed {
                        ElementState::Pressed
                    } else {
                        ElementState::Released
                    },
                    repeat: false,
                    platform_specific: KeyEventExtra {},
                },
                is_synthetic: false,
            },
        }),
    );
}

/// A key synthesized by the UIKit shell's native key/mouse controls. It uses
/// the same physical key table as a hardware keyboard, so game bindings see
/// one kind of event, but it is marked synthetic: `ios_input` must not mistake
/// an on-screen W for a physical keyboard taking the player into keyboard/mouse
/// mode.
pub(crate) fn send_synthetic_key(usage: u16, pressed: bool, repeat: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        return;
    };
    let physical_key = super::hardware_keyboard::physical_key(usize::from(usage));
    let logical_key = super::hardware_keyboard::logical_key(physical_key, "");
    let location = super::hardware_keyboard::location(physical_key);
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::KeyboardInput {
                device_id: DEVICE_ID,
                event: KeyEvent {
                    physical_key,
                    logical_key,
                    text: None,
                    location,
                    state: if pressed {
                        ElementState::Pressed
                    } else {
                        ElementState::Released
                    },
                    repeat,
                    platform_specific: KeyEventExtra {},
                },
                is_synthetic: true,
            },
        }),
    );
}

/// The shell's virtual mouse: motion in points, its position in physical pixels,
/// and its buttons and wheel. The shell owns the pointer there (a touch drag on
/// an iPhone), so these are the events it would have sent itself; GameController
/// mice reach the game through `hardware_mouse.rs` instead.
pub(crate) fn send_mouse_motion(dx: f64, dy: f64, x: f64, y: f64) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        return;
    };
    app_state::handle_nonuser_events(
        mtm,
        [
            EventWrapper::StaticEvent(Event::DeviceEvent {
                device_id: DEVICE_ID,
                event: DeviceEvent::MouseMotion { delta: (dx, dy) },
            }),
            EventWrapper::StaticEvent(Event::WindowEvent {
                window_id,
                event: WindowEvent::CursorMoved {
                    device_id: DEVICE_ID,
                    position: PhysicalPosition::new(x, y),
                },
            }),
        ],
    );
}

pub(crate) fn send_mouse_delta(dx: f64, dy: f64) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::DeviceEvent {
            device_id: DEVICE_ID,
            event: DeviceEvent::MouseMotion { delta: (dx, dy) },
        }),
    );
}

pub(crate) fn send_mouse_position(x: f64, y: f64) {
    let (Some(mtm), Some(window_id)) = (MainThreadMarker::new(), app_state::key_window_id()) else {
        return;
    };
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::CursorMoved {
                device_id: DEVICE_ID,
                position: PhysicalPosition::new(x, y),
            },
        }),
    );
}

pub(crate) fn send_mouse_button(button: u8, pressed: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        return;
    };
    let button = match button {
        0 => MouseButton::Left,
        1 => MouseButton::Right,
        2 => MouseButton::Middle,
        _ => return,
    };
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::MouseInput {
                device_id: DEVICE_ID,
                state: if pressed {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                button,
            },
        }),
    );
}

pub(crate) fn send_mouse_scroll(dx: f64, dy: f64) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(window_id) = app_state::key_window_id() else {
        return;
    };
    app_state::handle_nonuser_event(
        mtm,
        EventWrapper::StaticEvent(Event::WindowEvent {
            window_id,
            event: WindowEvent::MouseWheel {
                device_id: DEVICE_ID,
                delta: MouseScrollDelta::LineDelta(dx as f32, dy as f32),
                phase: TouchPhase::Moved,
            },
        }),
    );
}
