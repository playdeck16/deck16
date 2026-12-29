// SPDX-License-Identifier: GPL-3.0-only

//! Back to the game, or out of it: what Deck16 can do with a running game.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::RefCell;

/// What ends every program of the system: on a Mac Command and Q. Wine and
/// the emulators would end a game at once with it; Deck16 asks before.
/// Elsewhere Shift and Escape, as Escape alone belongs to the games' menus.
#[cfg(windows)]
fn keys() -> HotKey {
    HotKey::new(Some(Modifiers::SHIFT), Code::Escape)
}

/// On Linux held keys are told again and again, see [`on_keys`].
#[cfg(not(any(windows, target_os = "macos")))]
fn keys() -> HotKey {
    HotKey::new_with_repeat(Some(Modifiers::SHIFT), Code::Escape, true)
}

#[cfg(target_os = "macos")]
fn keys() -> HotKey {
    let q = layout::q();
    Q.store(q, std::sync::atomic::Ordering::Relaxed);
    let code = match q {
        0 => Code::KeyA,
        7 => Code::KeyX,
        _ => Code::KeyQ,
    };
    HotKey::new(Some(Modifiers::META), code)
}

/// The keys of [`keys`] for the log.
pub const KEYS: &str = if cfg!(target_os = "macos") {
    "Command+Q"
} else {
    "Shift+Escape"
};

/// The number of the key that writes a Q, as [`keys`] found it last.
#[cfg(target_os = "macos")]
static Q: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(12);

/// Where the letters are. The system numbers keys by their place, and in
/// France the Q is where others have the A.
#[cfg(target_os = "macos")]
mod layout {
    use std::ffi::c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        static kTISPropertyUnicodeKeyLayoutData: *const c_void;
        fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
        fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const c_void;
        fn LMGetKbdType() -> u8;
        fn UCKeyTranslate(
            layout: *const c_void,
            key: u16,
            action: u16,
            modifiers: u32,
            keyboard: u32,
            options: u32,
            dead: *mut u32,
            most: usize,
            length: *mut usize,
            text: *mut u16,
        ) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataGetBytePtr(data: *const c_void) -> *const c_void;
        fn CFRelease(object: *const c_void);
    }

    /// The key that means Q together with Command: the usual one, the one of
    /// the French keyboard or the one of Dvorak's. Only on the main thread.
    pub fn q() -> u16 {
        const USUAL: u16 = 12;
        const DOWN: u16 = 0;
        const COMMAND: u32 = 1;
        const NO_DEAD_KEYS: u32 = 1;
        // SAFETY: the source is asked for, used and given back here; its
        // layout belongs to it and is only read before that. The text has
        // the room that is named.
        unsafe {
            let source = TISCopyCurrentKeyboardLayoutInputSource();
            if source.is_null() {
                return USUAL;
            }
            let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            let found = if data.is_null() {
                None
            } else {
                let layout = CFDataGetBytePtr(data);
                [USUAL, 0, 7].into_iter().find(|&key| {
                    let (mut dead, mut length, mut text) = (0, 0, [0_u16; 4]);
                    let answer = UCKeyTranslate(
                        layout,
                        key,
                        DOWN,
                        COMMAND,
                        LMGetKbdType().into(),
                        NO_DEAD_KEYS,
                        &mut dead,
                        text.len(),
                        &mut length,
                        text.as_mut_ptr(),
                    );
                    answer == 0 && length == 1 && text[0] | 0x20 == u16::from(b'q')
                })
            };
            CFRelease(source);
            found.unwrap_or(USUAL)
        }
    }
}

thread_local! {
    /// Lives on the main thread, and only while a game is running: at other
    /// times the keys belong to whoever else wants them.
    static MANAGER: RefCell<Option<(GlobalHotKeyManager, HotKey)>> = const { RefCell::new(None) };
}

/// Looks at the keyboard itself while `running` says so, and calls `pressed`.
///
/// macOS reports no keys to other programs while a game has the screen for
/// itself, as Unreal Tournament does. Asking whether a key is down works all
/// the same, and needs no permission.
#[cfg(target_os = "macos")]
pub fn watch_keys(running: impl Fn() -> bool, in_front: impl Fn() -> bool, pressed: impl Fn()) {
    use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID};
    let state = CGEventSourceStateID::CombinedSessionState;
    let mut before = false;
    while running() {
        std::thread::sleep(std::time::Duration::from_millis(40));
        let now = CGEventSource::key_state(state, Q.load(std::sync::atomic::Ordering::Relaxed))
            && CGEventSource::flags_state(state).contains(CGEventFlags::MaskCommand);
        // Whoever ends another program meanwhile does not mean the game.
        if now && !before && in_front() {
            pressed();
        }
        before = now;
    }
}

/// Calls `pressed` whenever the keys are pressed, in whatever program.
///
/// On a Wayland desktop nobody hears that keys are let go if another window
/// comes to the front while they are down, as Deck16 does then. They would
/// count as held, and the next time would do nothing. So there every report
/// counts, except those of keys that stay down.
pub fn on_keys(pressed: impl Fn() + Send + Sync + 'static) {
    #[cfg(not(any(windows, target_os = "macos")))]
    let last = std::sync::Mutex::new(None::<std::time::Instant>);
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state != HotKeyState::Pressed {
            return;
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        if last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace(std::time::Instant::now())
            .is_some_and(|before| before.elapsed() < STAYS_DOWN)
        {
            return;
        }
        pressed();
    }));
}

/// Longer than a desktop waits before it repeats a key that stays down.
#[cfg(not(any(windows, target_os = "macos")))]
const STAYS_DOWN: std::time::Duration = std::time::Duration::from_millis(800);

/// Listens for the keys, or stops listening. Only on the main thread.
/// Returns whether the keys work; without them the game has its own way out.
pub fn listen(on: bool) -> bool {
    MANAGER.with_borrow_mut(|manager| {
        if let Some((old, keys)) = manager.take() {
            let _ = old.unregister(keys);
        }
        if !on {
            return true;
        }
        let Ok(new) = GlobalHotKeyManager::new() else {
            return false;
        };
        let keys = keys();
        let works = new.register(keys).is_ok();
        *manager = Some((new, keys));
        works
    })
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::rc::Retained;
    use objc2::{sel, MainThreadMarker};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
        NSRunningApplication,
    };
    use objc2_foundation::NSObjectProtocol;
    use std::sync::{Mutex, PoisonError};

    fn by_number(process: u32) -> Option<Retained<NSRunningApplication>> {
        NSRunningApplication::runningApplicationWithProcessIdentifier(process.try_into().ok()?)
    }

    /// Whether it is a program with windows of its own and a place in the
    /// Dock, as a game is.
    fn is_game(app: &NSRunningApplication) -> bool {
        app.activationPolicy() == NSApplicationActivationPolicy::Regular
    }

    /// The program with the window of the game that was started as
    /// `process`. Wine is only asked to start a game and hands it to a
    /// process of its own, in the same group.
    fn app(process: u32) -> Option<Retained<NSRunningApplication>> {
        /// Whom it was found to be last. Asking the system for a group of
        /// processes starts one more, several times a second.
        static LAST: Mutex<(u32, u32)> = Mutex::new((0, 0));
        let started = by_number(process);
        if started.as_deref().is_some_and(is_game) {
            return started;
        }
        let (of, last) = *LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if of == process {
            if let Some(app) = by_number(last).filter(|app| is_game(app) && !app.isTerminated()) {
                return Some(app);
            }
        }
        let group = std::process::Command::new("/usr/bin/pgrep")
            .args(["-g", &process.to_string()])
            .output()
            .ok()?;
        let game = String::from_utf8_lossy(&group.stdout)
            .lines()
            .filter_map(|line| by_number(line.trim().parse().ok()?))
            .find(|app| is_game(app));
        if let Some(number) = game
            .as_ref()
            .and_then(|app| app.processIdentifier().try_into().ok())
        {
            *LAST.lock().unwrap_or_else(PoisonError::into_inner) = (process, number);
        }
        game.or(started)
    }

    /// Where the game is, seen from the user.
    pub enum Place {
        NotYet,
        Behind,
        InFront,
    }

    /// The process that has the window. `None`: there is none just now.
    pub fn number_of(process: u32) -> Option<u32> {
        let app = app(process).filter(|app| is_game(app))?;
        app.processIdentifier().try_into().ok()
    }

    pub fn place_of(process: u32) -> Place {
        match app(process).filter(|app| is_game(app) && app.isFinishedLaunching()) {
            None => Place::NotYet,
            Some(app) if app.isActive() => Place::InFront,
            Some(_) => Place::Behind,
        }
    }

    /// Only on the main thread. Since macOS 14 a program only comes to the
    /// front if the one that is there makes way for it.
    pub fn bring_forward(process: u32) -> bool {
        let all = NSApplicationActivationOptions::ActivateAllWindows;
        let Some(app) = app(process) else {
            return false;
        };
        if let Some(main) = MainThreadMarker::new() {
            let deck16 = NSApplication::sharedApplication(main);
            if deck16.respondsToSelector(sel!(yieldActivationToApplication:)) {
                deck16.yieldActivationToApplication(&app);
                let me = NSRunningApplication::currentApplication();
                return app.activateFromApplication_options(&me, all);
            }
        }
        app.activateWithOptions(all)
    }

    /// Whether Deck16 is the program in use. Its window may have lost the
    /// keyboard meanwhile, when macOS went to another space for the game.
    pub fn deck16_in_use() -> bool {
        NSRunningApplication::currentApplication().isActive()
    }

    /// `bring_forward` shows it again.
    pub fn hide(process: u32) {
        if let Some(app) = app(process) {
            app.hide();
        }
    }

    pub fn ask_to_close(process: u32) -> bool {
        app(process).is_some_and(|app| app.terminate())
    }
}

#[cfg(windows)]
mod system {
    use std::time::Duration;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::ColorSystem::{GetDeviceGammaRamp, SetDeviceGammaRamp};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_MOUSE, VK_RETURN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetSystemMetrics,
        GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, GWL_STYLE,
        HWND_TOP, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, WM_CLOSE, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_CAPTION,
    };

    /// Where the window of a game is.
    pub enum Place {
        NotYet,
        InFront,
        Behind,
    }

    /// The program whose window is in use.
    fn in_use() -> u32 {
        let mut process = 0;
        // SAFETY: plain questions; without such a window it stays 0.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
        process
    }

    pub fn deck16_in_use() -> bool {
        in_use() == std::process::id()
    }

    /// The window in front, whoever it belongs to.
    pub fn in_front() -> isize {
        // SAFETY: a plain question.
        unsafe { GetForegroundWindow() as isize }
    }

    pub fn is_open(window: isize) -> bool {
        // SAFETY: plain questions, also about a window that is gone.
        unsafe { IsWindow(window as HWND) != 0 && IsWindowVisible(window as HWND) != 0 }
    }

    pub fn place_of(process: u32) -> Place {
        if in_use() == process {
            Place::InFront
        } else if windows(process).is_empty() {
            Place::NotYet
        } else {
            Place::Behind
        }
    }

    /// A game that asked for the full screen and did not get it, as without a
    /// proper graphics card, leaves its frameless window where Windows first
    /// put it, half outside the screen. That window belongs into the corner.
    pub fn straighten(process: u32) {
        for window in windows(process) {
            let mut place = RECT::default();
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: plain questions about a window; both answers are owned
            // here, and a window gone meanwhile only makes them fail.
            let known = unsafe {
                GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION
                    && GetWindowRect(window, &mut place) != 0
                    && GetMonitorInfoW(
                        MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                        &mut monitor,
                    ) != 0
            };
            let screen = monitor.rcMonitor;
            let size = |it: RECT| (it.right - it.left, it.bottom - it.top);
            if known
                && size(place) == size(screen)
                && (place.left, place.top) != (screen.left, screen.top)
            {
                // SAFETY: moves that window, nothing else.
                unsafe {
                    SetWindowPos(
                        window,
                        HWND_TOP,
                        screen.left,
                        screen.top,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    )
                };
            }
        }
    }

    /// Games are meant for the main screen, and are told its size. One that
    /// opens over another one all the same is taken over, once: whoever puts
    /// it there again means it. `moved` are the windows this was done to.
    /// Says whether it did something, for the log.
    pub fn to_main_screen(process: u32, moved: &mut Vec<isize>) -> bool {
        let mut any = false;
        for window in windows(process) {
            // SAFETY: a plain question; for a window that is gone it is 0.
            let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
            if style & WS_CAPTION == WS_CAPTION || moved.contains(&(window as isize)) {
                continue;
            }
            // The main screen is the one that begins at the corner of all.
            let Some([left, top, ..]) = covered(window) else {
                continue;
            };
            if (left, top) == (0, 0) {
                continue;
            }
            // SAFETY: two plain questions about the main screen.
            let (width, height) =
                unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
            moved.push(window as isize);
            // SAFETY: moves that window; one that is gone is refused.
            any |= unsafe {
                SetWindowPos(
                    window,
                    HWND_TOP,
                    0,
                    0,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                )
            } != 0;
        }
        any
    }

    /// The screen a window of the game covers: left, top, width and height.
    pub fn covered_screen(process: u32) -> Option<[i32; 4]> {
        windows(process).into_iter().find_map(covered)
    }

    fn covered(window: HWND) -> Option<[i32; 4]> {
        let mut place = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: plain questions about a window; both answers are owned
        // here, and a window gone meanwhile only makes them fail.
        let known = unsafe {
            IsIconic(window) == 0
                && GetWindowRect(window, &mut place) != 0
                && GetMonitorInfoW(
                    MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                ) != 0
        };
        let screen = monitor.rcMonitor;
        let covers = known
            && place.left <= screen.left
            && place.top <= screen.top
            && place.right >= screen.right
            && place.bottom >= screen.bottom;
        covers.then_some([
            screen.left,
            screen.top,
            screen.right - screen.left,
            screen.bottom - screen.top,
        ])
    }

    /// What is still missing until the game covers its screen again.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Missing {
        Nothing,
        /// It is still small, or not the one in front.
        Patience,
        /// It has no frame any more, but stands somewhere else.
        Place(isize),
        /// It came back as a window with a frame.
        FullScreen(isize),
    }

    fn missing(process: u32) -> Missing {
        let all = windows(process);
        if all.iter().any(|&window| covered(window).is_some()) {
            return Missing::Nothing;
        }
        let Some(&window) = all.iter().find(|&&window| !is_message(window)) else {
            return Missing::Patience;
        };
        // SAFETY: plain questions; for a window that is gone the answer is 0.
        let (small, style) = unsafe {
            (
                IsIconic(window) != 0,
                GetWindowLongW(window, GWL_STYLE) as u32,
            )
        };
        if small || in_use() != process {
            Missing::Patience
        } else if style & WS_CAPTION == WS_CAPTION {
            Missing::FullScreen(window as isize)
        } else {
            Missing::Place(window as isize)
        }
    }

    /// The games of the first two engines give up the full screen when
    /// another window comes to the front. Some come back as a window with a
    /// frame: told so by the keys they have for it, Alt and Enter, they take
    /// the screen again. Others lose the place of their frameless window: it
    /// is put over the `screen` it was on. Each is done once, and only when
    /// nothing changes by itself any more: most games manage it alone, and
    /// need a moment.
    /// Says what it did, for the log.
    pub fn cover_again(process: u32, screen: [i32; 4], runs: impl Fn() -> bool) -> &'static str {
        // What a key pressed together with Alt says of itself.
        const WITH_ALT: LPARAM = 1 << 29 | 0x1c << 16 | 1;
        const LET_GO: LPARAM = 1 << 31 | 1 << 30 | WITH_ALT;
        const LOOK_EVERY: Duration = Duration::from_millis(250);
        const STILL: u32 = 6;
        const LOOKS: u32 = 60;
        let (mut before, mut since) = (Missing::Patience, 0);
        let (mut placed, mut told) = (false, false);
        for _ in 0..LOOKS {
            std::thread::sleep(LOOK_EVERY);
            if !runs() {
                return "it has ended, or was left again";
            }
            let now = missing(process);
            since = if now == before { since + 1 } else { 0 };
            before = now;
            if since < STILL {
                continue;
            }
            since = 0;
            match now {
                Missing::Nothing if placed => return "put over the screen",
                Missing::Nothing if told => return "told to take the screen",
                Missing::Nothing => return "took the screen by itself",
                Missing::Place(window) if !placed => {
                    placed = true;
                    let [left, top, width, height] = screen;
                    // SAFETY: moves that window; one that is gone is refused.
                    unsafe {
                        SetWindowPos(
                            window as HWND,
                            HWND_TOP,
                            left,
                            top,
                            width,
                            height,
                            SWP_ASYNCWINDOWPOS,
                        )
                    };
                }
                Missing::FullScreen(window) if !told => {
                    told = true;
                    let window = window as HWND;
                    // SAFETY: two messages to it; as above.
                    unsafe {
                        PostMessageW(window, WM_SYSKEYDOWN, VK_RETURN.into(), WITH_ALT);
                        PostMessageW(window, WM_SYSKEYUP, VK_RETURN.into(), LET_GO);
                    }
                }
                _ => {}
            }
        }
        "it does not cover the screen"
    }

    /// How bright each step of a colour is on the main screen. Unreal II
    /// makes the whole screen brighter while it is in front, and one that
    /// falls over leaves it like that.
    pub struct Light(Box<[u16; 768]>);

    pub fn light() -> Option<Light> {
        let mut steps = Box::new([0_u16; 768]);
        // SAFETY: the list has the three times 256 steps Windows writes, and
        // the screen is given back.
        let known = unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let known = GetDeviceGammaRamp(screen, steps.as_mut_ptr().cast());
            ReleaseDC(std::ptr::null_mut(), screen);
            known != 0
        };
        known.then_some(Light(steps))
    }

    impl Light {
        pub fn put_back(&self) {
            // SAFETY: as above, only read this time.
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                SetDeviceGammaRamp(screen, self.0.as_ptr().cast());
                ReleaseDC(std::ptr::null_mut(), screen);
            }
        }
    }

    /// Whether it is a message of Windows, as a game shows one before it ends.
    /// The picture a game starts with is such a window too, but has no button.
    fn is_message(window: HWND) -> bool {
        let mut name = [0_u16; 16];
        // SAFETY: the text has the room that is named.
        let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
        let button: Vec<u16> = "Button\0".encode_utf16().collect();
        String::from_utf16_lossy(&name[..length.max(0) as usize]) == "#32770"
            // SAFETY: a plain question; the name ends with a zero.
            && !unsafe {
                FindWindowExW(
                    window,
                    std::ptr::null_mut(),
                    button.as_ptr(),
                    std::ptr::null(),
                )
            }
            .is_null()
    }

    /// A game waits for the answer to its message, and with the full screen
    /// in front of that nobody sees it: Unreal Tournament 2003 says so that
    /// its key is wrong. Lifts the message above the game.
    pub fn show_message(process: u32) {
        // From the top down.
        let windows = windows(process);
        let Some(&message) = windows.iter().skip(1).find(|&&window| is_message(window)) else {
            return;
        };
        if is_message(windows[0]) {
            return;
        }
        // SAFETY: lifts that window; one that is gone by now is refused.
        unsafe {
            SetWindowPos(
                message,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
            );
            SetForegroundWindow(message);
        }
    }

    /// The process that has the window. `None`: there is none just now.
    pub fn number_of(process: u32) -> Option<u32> {
        (!windows(process).is_empty()).then_some(process)
    }

    struct Search {
        process: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `windows` passes its own `Search`, which outlives the call.
        let search = unsafe { &mut *(search as *mut Search) };
        let mut process = 0;
        // SAFETY: plain questions about a window the system just named.
        unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process == search.process && IsWindowVisible(window) != 0 {
                search.found.push(window);
            }
        }
        1
    }

    fn windows(process: u32) -> Vec<HWND> {
        let mut search = Search {
            process,
            found: Vec::new(),
        };
        // SAFETY: `look` gets the pointer only during this call.
        unsafe { EnumWindows(Some(look), std::ptr::from_mut(&mut search) as LPARAM) };
        search.found
    }

    pub fn bring_forward(process: u32) -> bool {
        windows(process).first().is_some_and(|&window| {
            // Windows lets a program hand the front on only right after the
            // user has done something in it. Deck16 may have come there by
            // itself, when the game closed its window to open the next. A
            // movement of the mouse by nothing counts as well.
            let nothing = INPUT {
                r#type: INPUT_MOUSE,
                ..Default::default()
            };
            // SAFETY: a window that is gone by now is only refused, and the
            // size is that of the one input.
            unsafe {
                if deck16_in_use() {
                    SendInput(1, &nothing, size_of::<INPUT>() as i32);
                }
                if IsIconic(window) != 0 {
                    ShowWindow(window, SW_RESTORE);
                }
                // One that was small may be in front by now, and then this
                // is no longer for Deck16 to say.
                SetForegroundWindow(window) != 0 || GetForegroundWindow() == window
            }
        })
    }

    pub fn ask_to_close(process: u32) -> bool {
        let windows = windows(process);
        for &window in &windows {
            // SAFETY: as above.
            unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
        }
        !windows.is_empty()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    //! By way of X11, which also a Wayland desktop has for the games: they
    //! open their windows there, and Deck16 its own, see [`crate::graphics`].

    use std::collections::BTreeSet;
    use std::error::Error;
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{
        Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window,
    };
    use x11rb::rust_connection::RustConnection;

    type Answer<T> = Result<T, Box<dyn Error>>;

    struct Desk {
        connection: RustConnection,
        root: Window,
    }

    impl Desk {
        fn open() -> Answer<Desk> {
            let (connection, screen) = x11rb::connect(None)?;
            let root = connection.setup().roots[screen].root;
            Ok(Desk { connection, root })
        }

        fn atom(&self, name: &str) -> Answer<Atom> {
            let asked = self.connection.intern_atom(false, name.as_bytes())?;
            Ok(asked.reply()?.atom)
        }

        fn numbers(&self, of: Window, name: &str, kind: AtomEnum) -> Answer<Vec<u32>> {
            let name = self.atom(name)?;
            let asked = self
                .connection
                .get_property(false, of, name, kind, 0, 4096)?;
            Ok(asked.reply()?.value32().into_iter().flatten().collect())
        }

        /// The windows of these programs, the one on top last.
        fn windows(&self, of: &BTreeSet<u32>) -> Answer<Vec<Window>> {
            let all = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING", AtomEnum::WINDOW)?;
            let theirs = |window: &Window| {
                self.numbers(*window, "_NET_WM_PID", AtomEnum::CARDINAL)
                    .is_ok_and(|number| number.first().is_some_and(|one| of.contains(one)))
            };
            Ok(all.into_iter().filter(theirs).collect())
        }

        /// Asks the window manager to do something with a window.
        fn ask(&self, window: Window, what: &str, data: [u32; 5]) -> Answer<()> {
            let event = ClientMessageEvent::new(32, window, self.atom(what)?, data);
            let whom = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            self.connection.send_event(false, self.root, whom, event)?;
            // Heard only once it is on its way.
            self.connection.get_input_focus()?.reply()?;
            Ok(())
        }
    }

    /// Said by a program that stands in for the user, as a list of windows
    /// does. The window manager then does it without asking back.
    const FOR_THE_USER: u32 = 2;

    /// A program and all it has started.
    fn family(process: u32) -> BTreeSet<u32> {
        let above = |number: u32| {
            let line = std::fs::read_to_string(format!("/proc/{number}/stat")).ok()?;
            // Its name stands in brackets and may have some of its own.
            let rest = line.rsplit_once(") ")?.1;
            let mut rest = rest.split(' ').skip(1).map(str::parse::<u32>);
            Some((rest.next()?.ok()?, rest.next()?.ok()?))
        };
        // Each with its parent and its group.
        let all: Vec<(u32, u32, u32)> = std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .filter_map(|number| above(number).map(|(parent, group)| (number, parent, group)))
            .collect();
        let mut family = BTreeSet::from([process]);
        // Wine lets go of a game it starts, which then has no parent of ours.
        // It stays in the group of what Deck16 started.
        let group = all.iter().filter(|(_, _, group)| *group == process);
        family.extend(group.map(|(number, ..)| *number));
        // A game that Windows takes for a program of the command line gets a
        // group of its own from Wine, but it runs in the same Windows.
        if let Some(windows) = windows_of(process) {
            let same = all.iter().map(|(number, ..)| *number);
            family.extend(same.filter(|number| windows_of(*number).as_ref() == Some(&windows)));
        }
        loop {
            let before = family.len();
            for (number, parent, _) in &all {
                if family.contains(parent) {
                    family.insert(*number);
                }
            }
            if family.len() == before {
                return family;
            }
        }
    }

    /// The Windows folder a program was started with, if it is one of Wine.
    fn windows_of(process: u32) -> Option<Vec<u8>> {
        let told = std::fs::read(format!("/proc/{process}/environ")).ok()?;
        let mut all = told.split(|byte| *byte == 0);
        all.find(|line| line.starts_with(b"WINEPREFIX="))
            .map(<[u8]>::to_vec)
    }

    fn with_windows(of: &BTreeSet<u32>, mut each: impl FnMut(&Desk, Window) -> Answer<()>) -> bool {
        let mut all = || -> Answer<bool> {
            let desk = Desk::open()?;
            let windows = desk.windows(of)?;
            for window in &windows {
                each(&desk, *window)?;
            }
            Ok(!windows.is_empty())
        };
        all().unwrap_or(false)
    }

    fn activate(of: &BTreeSet<u32>) -> bool {
        with_windows(of, |desk, window| {
            desk.ask(window, "_NET_ACTIVE_WINDOW", [FOR_THE_USER, 0, 0, 0, 0])
        })
    }

    /// How long a window that was small gets until it is asked to the front.
    const TO_GROW: std::time::Duration = std::time::Duration::from_millis(200);

    /// Shows the ones of these windows again that made themselves small, as
    /// most games do when they leave the front. Asked to the front at once,
    /// one of Wine hears of that before it hears that it is not small any
    /// more, and makes itself small again.
    fn show(of: &BTreeSet<u32>) {
        let mut grows = false;
        with_windows(of, |desk, window| {
            let small = desk.atom("_NET_WM_STATE_HIDDEN")?;
            let states = desk.numbers(window, "_NET_WM_STATE", AtomEnum::ATOM)?;
            if states.contains(&small) {
                desk.connection.map_window(window)?.check()?;
                grows = true;
            }
            Ok(())
        });
        if grows {
            std::thread::sleep(TO_GROW);
        }
    }

    pub fn bring_forward(process: u32) -> bool {
        let family = family(process);
        show(&family);
        activate(&family)
    }

    /// Closes its windows as their own button would, so that a game writes
    /// its settings first. One without a window is asked as a program.
    pub fn ask_to_close(process: u32) -> bool {
        with_windows(&family(process), |desk, window| {
            desk.ask(window, "_NET_CLOSE_WINDOW", [0, FOR_THE_USER, 0, 0, 0])
        }) || std::process::Command::new("/bin/kill")
            .args(["-TERM", &process.to_string()])
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Brings a window of Deck16's own to the front, over a game that covers
    /// the screen. Its own only: the game is a child of Deck16, and would
    /// come to the front again after it.
    pub fn come_forward() -> bool {
        activate(&BTreeSet::from([std::process::id()]))
    }

    /// Lays the window of a game with Wine in the middle of its screen, each
    /// time it is seen in a new size. The old games open it in a corner,
    /// others with an edge at that of the screen. `last` is the size it was
    /// laid with before; where the user moves it afterwards, it stays.
    pub fn centre(process: u32, last: &mut (u32, u32)) {
        const SMALLEST: u32 = 400;
        if windows_of(process).is_none() {
            return;
        }
        with_windows(&family(process), |desk, window| {
            let states = desk.numbers(window, "_NET_WM_STATE", AtomEnum::ATOM)?;
            let whole = desk.atom("_NET_WM_STATE_FULLSCREEN")?;
            let small = desk.atom("_NET_WM_STATE_HIDDEN")?;
            let size = desk.connection.get_geometry(window)?.reply()?;
            let size = (u32::from(size.width), u32::from(size.height));
            if states.contains(&whole)
                || states.contains(&small)
                || size == *last
                || size.0 < SMALLEST
            {
                return Ok(());
            }
            let place = desk
                .connection
                .translate_coordinates(window, desk.root, 0, 0)?
                .reply()?;
            let (x, y) = (i32::from(place.dst_x), i32::from(place.dst_y));
            let screens = desk
                .connection
                .randr_get_monitors(desk.root, true)?
                .reply()?;
            let screens = screens.monitors.iter().map(|one| {
                [
                    one.x.into(),
                    one.y.into(),
                    one.width.into(),
                    one.height.into(),
                ]
            });
            let middle = (x + half(size.0), y + half(size.1));
            let Some(screen) = screens.into_iter().find(|&[left, top, width, height]| {
                (left..left + width).contains(&middle.0) && (top..top + height).contains(&middle.1)
            }) else {
                return Ok(());
            };
            let bar = desk.numbers(window, "_NET_FRAME_EXTENTS", AtomEnum::CARDINAL)?;
            let above = bar.get(2).map_or(0, |bar| half(*bar) * 2);
            let left = screen[0] + (screen[2] / 2 - half(size.0)).max(0);
            let top = screen[1] + (screen[3] / 2 - half(size.1)).max(above);
            // Counted from the picture itself, and only the place.
            const STATIC_PLACE: u32 = 10 | 1 << 8 | 1 << 9 | FOR_THE_USER << 12;
            let at = [
                STATIC_PLACE,
                left.cast_unsigned(),
                top.cast_unsigned(),
                0,
                0,
            ];
            desk.ask(window, "_NET_MOVERESIZE_WINDOW", at)?;
            *last = size;
            Ok(())
        });
    }

    fn half(length: u32) -> i32 {
        i32::try_from(length / 2).unwrap_or(0)
    }

    /// How often the screen at this place shows a picture in a second.
    pub fn beat_at(x: i32, y: i32) -> Option<u32> {
        let find = || -> Answer<Option<u32>> {
            let desk = Desk::open()?;
            let asked = desk
                .connection
                .randr_get_screen_resources_current(desk.root)?;
            let all = asked.reply()?;
            for crtc in all.crtcs {
                let asked = desk
                    .connection
                    .randr_get_crtc_info(crtc, all.config_timestamp)?;
                let screen = asked.reply()?;
                if screen.mode == 0 || (i32::from(screen.x), i32::from(screen.y)) != (x, y) {
                    continue;
                }
                let mode = all.modes.iter().find(|mode| mode.id == screen.mode);
                return Ok(mode.and_then(|mode| {
                    beats(mode.dot_clock, mode.htotal.into(), mode.vtotal.into())
                }));
            }
            Ok(None)
        };
        find().ok().flatten()
    }

    /// Points drawn in a second, by those of a whole picture.
    fn beats(points: u32, across: u32, down: u32) -> Option<u32> {
        let picture = f64::from(across) * f64::from(down);
        let beats = (f64::from(points) / picture).round();
        (picture > 0.0 && (24.0..=1000.0).contains(&beats)).then_some(beats as u32)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_screen_is_counted_by_its_points() {
            // 1920 x 1080 as nearly every laptop has it.
            assert_eq!(beats(141_000_000, 2104, 1116), Some(60));
            assert_eq!(beats(0, 2104, 1116), None);
            assert_eq!(beats(141_000_000, 0, 0), None);
        }

        #[test]
        fn a_family_has_what_a_program_started() {
            let mut child = std::process::Command::new("sleep")
                .arg("5")
                .spawn()
                .unwrap();
            let family = family(std::process::id());
            assert!(family.contains(&std::process::id()) && family.contains(&child.id()));
            let _ = child.kill();
            let _ = child.wait();
        }

        #[test]
        fn a_family_has_what_runs_in_the_same_windows() {
            use std::os::unix::process::CommandExt;
            let start = |folder: &str| {
                std::process::Command::new("sleep")
                    .arg("5")
                    .env("WINEPREFIX", folder)
                    .process_group(0)
                    .spawn()
                    .unwrap()
            };
            let mut all = [start("/a"), start("/a"), start("/b")];
            let family = family(all[0].id());
            assert!(family.contains(&all[1].id()) && !family.contains(&all[2].id()));
            for child in &mut all {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        #[test]
        fn a_family_has_what_a_program_let_go_of() {
            use std::io::Read;
            use std::os::unix::process::CommandExt;
            // The shell starts one that a second shell leaves alone at once.
            let mut shell = std::process::Command::new("sh")
                .args(["-c", "(sleep 5 & echo $!); sleep 5"])
                .stdout(std::process::Stdio::piped())
                .process_group(0)
                .spawn()
                .unwrap();
            let mut said = [0; 32];
            let length = shell.stdout.as_mut().unwrap().read(&mut said).unwrap();
            let left = String::from_utf8_lossy(&said[..length]);
            let family = family(shell.id());
            assert!(family.contains(&left.trim().parse().unwrap()));
            let _ = std::process::Command::new("kill")
                .args(["--", &format!("-{}", shell.id())])
                .status();
            let _ = shell.wait();
        }
    }
}

#[cfg(target_os = "macos")]
pub use system::hide;
pub use system::{ask_to_close, bring_forward};
#[cfg(not(any(windows, target_os = "macos")))]
pub use system::{beat_at, centre, come_forward};
#[cfg(windows)]
pub use system::{
    cover_again, covered_screen, in_front, is_open, light, show_message, straighten, to_main_screen,
};
#[cfg(any(windows, target_os = "macos"))]
pub use system::{deck16_in_use, number_of, place_of, Place};
