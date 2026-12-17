// SPDX-License-Identifier: GPL-3.0-only

//! The controller, as far as Deck16 needs it while a game runs: holding
//! Start and Select together asks whether to leave the game, and in that
//! question the controller chooses.
//!
//! The game reads the controller as well; Deck16 only looks.

use std::time::{Duration, Instant};

use serde::Serialize;

/// How long Start and Select are held before Deck16 asks. A short press of
/// both belongs to the game.
const HOLD: Duration = Duration::from_millis(900);
const LOOK_EVERY: Duration = Duration::from_millis(40);

/// A button that means something in Deck16's own questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PadButton {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
}

/// What is held on all controllers together.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub start: bool,
    pub select: bool,
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub confirm: bool,
    pub back: bool,
}

impl Held {
    fn buttons(self) -> [(bool, PadButton); 6] {
        [
            (self.up, PadButton::Up),
            (self.down, PadButton::Down),
            (self.left, PadButton::Left),
            (self.right, PadButton::Right),
            (self.confirm, PadButton::Confirm),
            (self.back, PadButton::Back),
        ]
    }
}

/// Watches the controllers while `running` says so. `leave` is called once
/// Start and Select have been held long enough, `pressed` for each button
/// that goes down.
pub fn watch(running: impl Fn() -> bool, leave: impl Fn(), pressed: impl Fn(PadButton)) {
    let mut before = Held::default();
    let mut since: Option<Instant> = None;
    let mut asked = false;
    while running() {
        std::thread::sleep(LOOK_EVERY);
        let now = system::held();
        if now.start && now.select {
            let since = *since.get_or_insert_with(Instant::now);
            // Once for each time they are held.
            if since.elapsed() >= HOLD && !asked {
                asked = true;
                leave();
            }
        } else {
            since = None;
            asked = false;
        }
        for ((down, button), (was, _)) in now.buttons().into_iter().zip(before.buttons()) {
            if down && !was {
                pressed(button);
            }
        }
        before = now;
    }
}

/// Lets the controllers be read while another program is in front. Once,
/// on the main thread.
pub fn prepare() {
    system::prepare();
}

#[cfg(target_os = "macos")]
mod system {
    use super::Held;
    use objc2_game_controller::{GCController, GCControllerButtonInput, GCExtendedGamepad};

    pub fn prepare() {
        // SAFETY: plain class methods of the framework.
        unsafe {
            GCController::setShouldMonitorBackgroundEvents(true);
            let _ = GCController::controllers();
        }
    }

    fn down(button: Option<&GCControllerButtonInput>) -> bool {
        // SAFETY: reading the state of an element.
        button.is_some_and(|button| unsafe { button.isPressed() })
    }

    pub fn held() -> Held {
        let mut held = Held::default();
        // SAFETY: reading the controllers and the state of their elements.
        unsafe {
            for controller in GCController::controllers() {
                let Some(pad): Option<objc2::rc::Retained<GCExtendedGamepad>> =
                    controller.extendedGamepad()
                else {
                    continue;
                };
                let dpad = pad.dpad();
                let stick = pad.leftThumbstick();
                let (x, y) = (stick.xAxis().value(), stick.yAxis().value());
                held.start |= down(Some(&pad.buttonMenu()));
                held.select |= down(pad.buttonOptions().as_deref());
                held.up |= down(Some(&dpad.up())) || y > 0.6;
                held.down |= down(Some(&dpad.down())) || y < -0.6;
                held.left |= down(Some(&dpad.left())) || x < -0.6;
                held.right |= down(Some(&dpad.right())) || x > 0.6;
                held.confirm |= down(Some(&pad.buttonA()));
                held.back |= down(Some(&pad.buttonB()));
            }
        }
        held
    }
}

#[cfg(windows)]
mod system {
    use super::Held;
    use windows_sys::Win32::UI::Input::XboxController::{
        XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
        XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
        XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_START, XINPUT_STATE,
    };

    pub fn prepare() {}

    pub fn held() -> Held {
        let mut held = Held::default();
        for user in 0..4 {
            // SAFETY: XInput fills the state it is given.
            let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
            if unsafe { XInputGetState(user, &mut state) } != 0 {
                continue;
            }
            let pad = state.Gamepad;
            let on = |bit: u16| pad.wButtons & bit != 0;
            const FAR: i16 = 20_000;
            held.start |= on(XINPUT_GAMEPAD_START);
            held.select |= on(XINPUT_GAMEPAD_BACK);
            held.up |= on(XINPUT_GAMEPAD_DPAD_UP) || pad.sThumbLY > FAR;
            held.down |= on(XINPUT_GAMEPAD_DPAD_DOWN) || pad.sThumbLY < -FAR;
            held.left |= on(XINPUT_GAMEPAD_DPAD_LEFT) || pad.sThumbLX < -FAR;
            held.right |= on(XINPUT_GAMEPAD_DPAD_RIGHT) || pad.sThumbLX > FAR;
            held.confirm |= on(XINPUT_GAMEPAD_A);
            held.back |= on(XINPUT_GAMEPAD_B);
        }
        held
    }
}

/// Elsewhere the keys are the way out for now.
#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use super::Held;

    pub fn prepare() {}

    pub fn held() -> Held {
        Held::default()
    }
}
