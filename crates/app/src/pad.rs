// SPDX-License-Identifier: GPL-3.0-only

//! The controller, as far as Deck16 needs it while a game runs: holding
//! Start and Select together asks whether to leave the game, and in that
//! question the controller chooses.
//!
//! The game reads the controller as well; Deck16 only looks.

use std::time::{Duration, Instant};

use deck16_core::controls::Control;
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
    /// The button in the middle with the sign of the maker.
    pub home: bool,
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
/// Home, or Start and Select, have been held long enough, `pressed` for each button
/// that goes down.
pub fn watch(running: impl Fn() -> bool, leave: impl Fn(), pressed: impl Fn(PadButton)) {
    let mut before = Held::default();
    let mut since: Option<Instant> = None;
    let mut asked = false;
    while running() {
        std::thread::sleep(LOOK_EVERY);
        let now = system::held();
        if (now.start && now.select) || now.home {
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

/// A controller that is connected, and what kind of symbols its buttons
/// carry: playstation (✕ ○ □ △), nintendo (B A Y X) or xbox (A B X Y).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pad {
    pub name: String,
    pub kind: &'static str,
}

/// The kind of a controller by how it calls itself.
fn kind_of(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    if [
        "dualshock",
        "dualsense",
        "playstation",
        "ps3",
        "ps4",
        "ps5",
        "sony",
    ]
    .iter()
    .any(|word| name.contains(word))
    {
        "playstation"
    } else if ["nintendo", "switch", "joy-con", "pro controller"]
        .iter()
        .any(|word| name.contains(word))
    {
        "nintendo"
    } else {
        "xbox"
    }
}

/// The controllers there are now.
pub fn connected() -> Vec<Pad> {
    system::names()
        .into_iter()
        .map(|name| Pad {
            kind: kind_of(&name),
            name,
        })
        .collect()
}

/// The buttons of the first controller, for the games that count them.
/// `None` where there is no controller, or where macOS is not the one that
/// names them.
pub fn buttons() -> Option<Vec<String>> {
    system::buttons()
}

/// The next button that goes down on any controller, within `wait`.
pub fn next_press(wait: Duration) -> Option<Control> {
    let until = Instant::now() + wait;
    // What is held already does not count, only what is pressed anew.
    let mut before = system::pressed();
    while Instant::now() < until {
        std::thread::sleep(LOOK_EVERY);
        let now = system::pressed();
        if let Some(new) = now.iter().find(|control| !before.contains(control)) {
            return Some(*new);
        }
        before = now;
    }
    None
}

/// Lets the controllers be read while another program is in front. Once,
/// on the main thread.
pub fn prepare() {
    system::prepare();
}

#[cfg(target_os = "macos")]
mod system {
    use super::{Control, Held};
    use deck16_core::classic;
    use objc2_game_controller::{
        GCController, GCControllerButtonInput, GCDevice, GCExtendedGamepad, GCSystemGestureState,
    };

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

    pub fn names() -> Vec<String> {
        // SAFETY: reading the controllers and their names.
        unsafe {
            GCController::controllers()
                .iter()
                .map(|controller| {
                    let category = controller.productCategory().to_string();
                    let vendor = controller.vendorName().map(|name| name.to_string());
                    match vendor {
                        Some(vendor) if !vendor.is_empty() && vendor != category => {
                            format!("{vendor} ({category})")
                        }
                        _ => category,
                    }
                })
                .collect()
        }
    }

    pub fn buttons() -> Option<Vec<String>> {
        // SAFETY: reading the first controller and the names of its elements.
        let (category, names): (String, Vec<String>) = unsafe {
            let controller = GCController::controllers().iter().next()?;
            let profile = controller.physicalInputProfile();
            let buttons = profile.buttons();
            let names = buttons.keys().map(|name| name.to_string()).collect();
            (controller.productCategory().to_string(), names)
        };
        Some(classic::named_by_place(
            &category,
            classic::button_names(names),
        ))
    }

    pub fn pressed() -> Vec<Control> {
        let mut pressed = Vec::new();
        // SAFETY: reading the controllers and the state of their elements.
        unsafe {
            for controller in GCController::controllers() {
                let Some(pad): Option<objc2::rc::Retained<GCExtendedGamepad>> =
                    controller.extendedGamepad()
                else {
                    continue;
                };
                let dpad = pad.dpad();
                let category = controller.productCategory().to_string();
                let [a, b, x, y] = if classic::is_labelled_like_nintendo(&category) {
                    [Control::East, Control::South, Control::North, Control::West]
                } else {
                    [Control::South, Control::East, Control::West, Control::North]
                };
                let buttons = [
                    (Some(pad.buttonA()), a),
                    (Some(pad.buttonB()), b),
                    (Some(pad.buttonX()), x),
                    (Some(pad.buttonY()), y),
                    (Some(pad.leftShoulder()), Control::LeftShoulder),
                    (Some(pad.rightShoulder()), Control::RightShoulder),
                    (Some(pad.leftTrigger()), Control::LeftTrigger),
                    (Some(pad.rightTrigger()), Control::RightTrigger),
                    (pad.buttonOptions(), Control::Back),
                    (Some(pad.buttonMenu()), Control::Start),
                    (pad.leftThumbstickButton(), Control::LeftStick),
                    (pad.rightThumbstickButton(), Control::RightStick),
                    (Some(dpad.up()), Control::DpadUp),
                    (Some(dpad.down()), Control::DpadDown),
                    (Some(dpad.left()), Control::DpadLeft),
                    (Some(dpad.right()), Control::DpadRight),
                ];
                for (button, control) in buttons {
                    if down(button.as_deref()) && !pressed.contains(&control) {
                        pressed.push(control);
                    }
                }
            }
        }
        pressed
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
                if let Some(home) = pad.buttonHome() {
                    // Otherwise macOS opens its own overlay with it. Where
                    // its settings insist on that, Start and Select remain.
                    if home.preferredSystemGestureState() != GCSystemGestureState::Disabled {
                        home.setPreferredSystemGestureState(GCSystemGestureState::Disabled);
                    }
                    held.home |= home.isPressed();
                }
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
    use super::{Control, Held};
    use windows_sys::Win32::UI::Input::XboxController::{
        XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
        XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
        XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
        XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
        XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE,
    };

    pub fn prepare() {}

    fn states() -> Vec<windows_sys::Win32::UI::Input::XboxController::XINPUT_GAMEPAD> {
        (0..4)
            .filter_map(|user| {
                // SAFETY: XInput fills the state it is given.
                let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
                (unsafe { XInputGetState(user, &mut state) } == 0).then_some(state.Gamepad)
            })
            .collect()
    }

    pub fn buttons() -> Option<Vec<String>> {
        // Windows shows every one of them alike, see `classic::windows_key`.
        (!states().is_empty()).then(Vec::new)
    }

    pub fn names() -> Vec<String> {
        states()
            .iter()
            .map(|_| "Xbox Controller".to_owned())
            .collect()
    }

    pub fn pressed() -> Vec<Control> {
        let mut pressed = Vec::new();
        for pad in states() {
            let on = |bit: u16| pad.wButtons & bit != 0;
            let buttons = [
                (on(XINPUT_GAMEPAD_A), Control::South),
                (on(XINPUT_GAMEPAD_B), Control::East),
                (on(XINPUT_GAMEPAD_X), Control::West),
                (on(XINPUT_GAMEPAD_Y), Control::North),
                (on(XINPUT_GAMEPAD_LEFT_SHOULDER), Control::LeftShoulder),
                (on(XINPUT_GAMEPAD_RIGHT_SHOULDER), Control::RightShoulder),
                (pad.bLeftTrigger > 128, Control::LeftTrigger),
                (pad.bRightTrigger > 128, Control::RightTrigger),
                (on(XINPUT_GAMEPAD_BACK), Control::Back),
                (on(XINPUT_GAMEPAD_START), Control::Start),
                (on(XINPUT_GAMEPAD_LEFT_THUMB), Control::LeftStick),
                (on(XINPUT_GAMEPAD_RIGHT_THUMB), Control::RightStick),
                (on(XINPUT_GAMEPAD_DPAD_UP), Control::DpadUp),
                (on(XINPUT_GAMEPAD_DPAD_DOWN), Control::DpadDown),
                (on(XINPUT_GAMEPAD_DPAD_LEFT), Control::DpadLeft),
                (on(XINPUT_GAMEPAD_DPAD_RIGHT), Control::DpadRight),
            ];
            for (down, control) in buttons {
                if down && !pressed.contains(&control) {
                    pressed.push(control);
                }
            }
        }
        pressed
    }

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
    use super::{Control, Held};

    pub fn prepare() {}

    pub fn buttons() -> Option<Vec<String>> {
        None
    }

    pub fn names() -> Vec<String> {
        Vec::new()
    }

    pub fn pressed() -> Vec<Control> {
        Vec::new()
    }

    pub fn held() -> Held {
        Held::default()
    }
}
