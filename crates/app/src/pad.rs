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
    use std::mem;
    use windows_sys::Win32::Media::Multimedia::{joyGetDevCapsW, joyGetPosEx, JOYCAPSW, JOYINFOEX};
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

    #[link(name = "winmm")]
    extern "system" {
        fn joyConfigChanged(flags: u32) -> u32;
    }
    /// Everything there is to know of how a joystick stands.
    const JOY_RETURNALL: u32 = 0xff;
    const SONY: u16 = 0x054c;
    const NINTENDO: u16 = 0x057e;

    /// What the way above does not know: the controllers of Sony and
    /// Nintendo, that Windows shows as joysticks. With who made each, which
    /// one it is, and how it stands.
    fn others() -> Vec<(u16, u16, JOYINFOEX)> {
        (0..16)
            .filter_map(|number| {
                // SAFETY: both are filled by Windows, which is told how large
                // they are.
                unsafe {
                    let mut caps: JOYCAPSW = mem::zeroed();
                    let long = mem::size_of::<JOYCAPSW>() as u32;
                    if joyGetDevCapsW(number, &mut caps, long) != 0 {
                        return None;
                    }
                    let (maker, kind) = (caps.wMid, caps.wPid);
                    if maker != SONY && maker != NINTENDO {
                        return None;
                    }
                    let mut now: JOYINFOEX = mem::zeroed();
                    now.dwSize = mem::size_of::<JOYINFOEX>() as u32;
                    now.dwFlags = JOY_RETURNALL;
                    (joyGetPosEx(number as u32, &mut now) == 0).then_some((maker, kind, now))
                }
            })
            .collect()
    }

    /// How a controller of Sony stands, all of which count their buttons
    /// alike. The last one is the one with the sign of the maker.
    fn of_sony(now: &JOYINFOEX) -> (Vec<Control>, bool) {
        const BUTTONS: [Control; 12] = [
            Control::West,
            Control::South,
            Control::East,
            Control::North,
            Control::LeftShoulder,
            Control::RightShoulder,
            Control::LeftTrigger,
            Control::RightTrigger,
            Control::Back,
            Control::Start,
            Control::LeftStick,
            Control::RightStick,
        ];
        let (buttons, cross) = (now.dwButtons, now.dwPOV);
        let mut down: Vec<Control> = (0..BUTTONS.len())
            .filter(|at| buttons & (1 << at) != 0)
            .map(|at| BUTTONS[at])
            .collect();
        // In hundredths of a degree from the top, and far beyond for none.
        for (control, held) in [
            (
                Control::DpadUp,
                cross <= 4500 || (31500..36000).contains(&cross),
            ),
            (Control::DpadRight, (4500..=13500).contains(&cross)),
            (Control::DpadDown, (13500..=22500).contains(&cross)),
            (Control::DpadLeft, (22500..=31500).contains(&cross)),
        ] {
            if held {
                down.push(control);
            }
        }
        (down, buttons & (1 << BUTTONS.len()) != 0)
    }

    fn sonys() -> Vec<(Vec<Control>, bool, JOYINFOEX)> {
        let sonys = others().into_iter().filter(|(maker, ..)| *maker == SONY);
        sonys
            .map(|(_, _, now)| {
                let (down, home) = of_sony(&now);
                (down, home, now)
            })
            .collect()
    }

    pub fn names() -> Vec<String> {
        let known = |all: Vec<(u16, u16, JOYINFOEX)>| {
            all.into_iter().map(|(maker, kind, _)| match (maker, kind) {
                (SONY, 0x0ce6 | 0x0df2) => "DualSense".to_owned(),
                (SONY, _) => "DualShock 4".to_owned(),
                _ => "Nintendo Switch Pro Controller".to_owned(),
            })
        };
        let mut all: Vec<String> = states()
            .iter()
            .map(|_| "Xbox Controller".to_owned())
            .collect();
        all.extend(known(others()));
        if all.is_empty() {
            // One that was switched on since is listed only after this.
            // SAFETY: takes nothing and only makes Windows look anew.
            unsafe { joyConfigChanged(0) };
            all.extend(known(others()));
        }
        all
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
        for control in sonys().into_iter().flat_map(|(down, ..)| down) {
            if !pressed.contains(&control) {
                pressed.push(control);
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
        for (down, home, now) in sonys() {
            let on = |control| down.contains(&control);
            const NEAR: u32 = 13_000;
            const FAR: u32 = 52_000;
            held.start |= on(Control::Start);
            held.select |= on(Control::Back);
            held.home |= home;
            held.up |= on(Control::DpadUp) || now.dwYpos < NEAR;
            held.down |= on(Control::DpadDown) || now.dwYpos > FAR;
            held.left |= on(Control::DpadLeft) || now.dwXpos < NEAR;
            held.right |= on(Control::DpadRight) || now.dwXpos > FAR;
            held.confirm |= on(Control::South);
            held.back |= on(Control::East);
        }
        held
    }
}

/// Linux gives every controller a file, `/dev/input/js0` and so on. Read from
/// its beginning, it tells first how everything on it stands. Which number is
/// which button follows from the list of its buttons in `/sys`, so no list of
/// makers is needed.
#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use super::{Control, Held};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Read;
    use std::sync::{Mutex, PoisonError};

    /// The kernel's own numbers for the buttons, `linux/input-event-codes.h`.
    const BUTTONS: [(u16, Control); 12] = [
        (0x130, Control::South),
        (0x131, Control::East),
        (0x133, Control::North),
        (0x134, Control::West),
        (0x136, Control::LeftShoulder),
        (0x137, Control::RightShoulder),
        (0x138, Control::LeftTrigger),
        (0x139, Control::RightTrigger),
        (0x13a, Control::Back),
        (0x13b, Control::Start),
        (0x13d, Control::LeftStick),
        (0x13e, Control::RightStick),
    ];
    const HOME: u16 = 0x13c;
    /// The controllers of Microsoft, and all that behave like one, call the
    /// left button X, and the kernel has given that the number of the upper
    /// one, and the other way round.
    const MICROSOFT: &str = "045e";
    const LIKE_MICROSOFT: &str = "xpad";
    const DPAD: [(u16, Control); 4] = [
        (0x220, Control::DpadUp),
        (0x221, Control::DpadDown),
        (0x222, Control::DpadLeft),
        (0x223, Control::DpadRight),
    ];
    const STICK: [u16; 2] = [0, 1];
    const TRIGGERS: [(u16, Control); 2] = [(2, Control::LeftTrigger), (5, Control::RightTrigger)];
    const HAT: [u16; 2] = [16, 17];
    /// Of 32767 to each side.
    const FAR: i16 = 20_000;

    struct Pad {
        file: fs::File,
        name: String,
        swapped: bool,
        buttons: Vec<u16>,
        axes: Vec<u16>,
        down: BTreeMap<u16, bool>,
        at: BTreeMap<u16, i16>,
    }

    static PADS: Mutex<BTreeMap<u32, Pad>> = Mutex::new(BTreeMap::new());

    /// The numbers that are set in a list of bits as `/sys` writes it: words
    /// of 64 bits, the highest first.
    pub(super) fn bits(text: &str) -> Vec<u16> {
        let words = text.split_whitespace().rev().enumerate();
        words
            .flat_map(|(at, word)| {
                let word = u64::from_str_radix(word, 16).unwrap_or(0);
                (0..64)
                    .filter(move |bit| word & (1 << bit) != 0)
                    .map(move |bit| (at * 64 + bit) as u16)
            })
            .collect()
    }

    /// In the order the kernel counts the buttons of such a file: from the
    /// first one of a joystick on, and those before it after that.
    pub(super) fn counted(all: &[u16]) -> Vec<u16> {
        const FIRST: u16 = 0x120;
        const BEFORE: u16 = 0x100;
        let from = all.iter().filter(|code| **code >= FIRST);
        let before = all.iter().filter(|code| (BEFORE..FIRST).contains(*code));
        from.chain(before).copied().collect()
    }

    fn open(number: u32) -> Option<Pad> {
        use std::os::unix::fs::OpenOptionsExt;
        const NONBLOCK: i32 = 0o4000;
        let about = |what: &str| {
            fs::read_to_string(format!("/sys/class/input/js{number}/device/{what}")).ok()
        };
        let buttons = counted(&bits(&about("capabilities/key")?));
        // Motion sensors and touchpads have such a file too, and no A.
        if !buttons.contains(&BUTTONS[0].0) {
            return None;
        }
        Some(Pad {
            file: fs::OpenOptions::new()
                .read(true)
                .custom_flags(NONBLOCK)
                .open(format!("/dev/input/js{number}"))
                .ok()?,
            name: about("name")?.trim().to_owned(),
            swapped: about("id/vendor")?.trim() == MICROSOFT
                || fs::read_link(format!("/sys/class/input/js{number}/device/device/driver"))
                    .is_ok_and(|driver| driver.ends_with(LIKE_MICROSOFT)),
            axes: bits(&about("capabilities/abs")?),
            buttons,
            down: BTreeMap::new(),
            at: BTreeMap::new(),
        })
    }

    impl Pad {
        /// Takes in what happened since. False once it is gone.
        fn read(&mut self) -> bool {
            // Time, value, kind and number.
            let mut event = [0u8; 8];
            loop {
                match self.file.read(&mut event) {
                    Ok(8) => {}
                    Ok(_) => return false,
                    Err(error) => return error.kind() == std::io::ErrorKind::WouldBlock,
                }
                let value = i16::from_le_bytes([event[4], event[5]]);
                let number = usize::from(event[7]);
                // The highest bit says that it only tells how things stand.
                match event[6] & 0x7f {
                    1 => {
                        if let Some(code) = self.buttons.get(number) {
                            self.down.insert(*code, value != 0);
                        }
                    }
                    2 => {
                        if let Some(code) = self.axes.get(number) {
                            self.at.insert(*code, value);
                        }
                    }
                    _ => {}
                }
            }
        }

        fn is(&self, code: u16) -> bool {
            self.down.get(&code).copied().unwrap_or(false)
        }

        fn axis(&self, code: u16) -> i16 {
            self.at.get(&code).copied().unwrap_or(0)
        }

        fn pressed(&self) -> Vec<Control> {
            let mut pressed = Vec::new();
            let mut add = |on: bool, control: Control| {
                if on && !pressed.contains(&control) {
                    pressed.push(control);
                }
            };
            for (code, control) in BUTTONS {
                let control = match control {
                    Control::North if self.swapped => Control::West,
                    Control::West if self.swapped => Control::North,
                    other => other,
                };
                add(self.is(code), control);
            }
            for (code, control) in DPAD {
                add(self.is(code), control);
            }
            for (code, control) in TRIGGERS {
                add(self.axis(code) > 0 && self.at.contains_key(&code), control);
            }
            let [across, down] = HAT.map(|code| self.axis(code));
            add(down < 0, Control::DpadUp);
            add(down > 0, Control::DpadDown);
            add(across < 0, Control::DpadLeft);
            add(across > 0, Control::DpadRight);
            pressed
        }
    }

    /// Looks at every controller, also at one that has just been connected.
    fn with_all<T>(look: impl Fn(&Pad) -> T) -> Vec<T> {
        let mut pads = PADS.lock().unwrap_or_else(PoisonError::into_inner);
        for number in 0..8 {
            if let std::collections::btree_map::Entry::Vacant(free) = pads.entry(number) {
                if let Some(pad) = open(number) {
                    free.insert(pad);
                }
            }
        }
        pads.retain(|_, pad| pad.read());
        pads.values().map(look).collect()
    }

    pub fn prepare() {}

    /// The games see every one of them alike, see `packaging/linux/pads.c`.
    pub fn buttons() -> Option<Vec<String>> {
        (!names().is_empty()).then(deck16_core::classic::linux_buttons)
    }

    pub fn names() -> Vec<String> {
        with_all(|pad| pad.name.clone())
    }

    pub fn pressed() -> Vec<Control> {
        let mut all: Vec<Control> = Vec::new();
        for control in with_all(Pad::pressed).into_iter().flatten() {
            if !all.contains(&control) {
                all.push(control);
            }
        }
        all
    }

    pub fn held() -> Held {
        let mut held = Held::default();
        let looked = with_all(|pad| {
            let [across, down] = STICK.map(|code| pad.axis(code));
            (pad.pressed(), pad.is(HOME), across, down)
        });
        for (pressed, home, across, down) in looked {
            let is = |control| pressed.contains(&control);
            held.start |= is(Control::Start);
            held.select |= is(Control::Back);
            held.home |= home;
            held.up |= is(Control::DpadUp) || down < -FAR;
            held.down |= is(Control::DpadDown) || down > FAR;
            held.left |= is(Control::DpadLeft) || across < -FAR;
            held.right |= is(Control::DpadRight) || across > FAR;
            held.confirm |= is(Control::South);
            held.back |= is(Control::East);
        }
        held
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::system::{bits, counted};

    #[test]
    fn the_buttons_are_counted_as_the_kernel_does() {
        // An Xbox controller: the word for 0x100 to 0x13f, and four empty.
        let all = bits("7cdb000000000000 0 0 0 0");
        assert_eq!(all.first(), Some(&0x130));
        let counted_all = counted(&all);
        let expected = [
            0x130, 0x131, 0x133, 0x134, 0x136, 0x137, 0x13a, 0x13b, 0x13c, 0x13d, 0x13e,
        ];
        assert_eq!(counted_all, expected);
        assert_eq!(counted(&[0x100, 0x130]), [0x130, 0x100]);
        assert_eq!(bits("3003f"), [0, 1, 2, 3, 4, 5, 16, 17]);
    }
}
