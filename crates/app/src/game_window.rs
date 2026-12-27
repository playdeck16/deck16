// SPDX-License-Identifier: GPL-3.0-only

//! Back to the game, or out of it: what Deck16 can do with a running game.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::RefCell;

/// What ends every program of the system: on a Mac Command and Q. Wine and
/// the emulators would end a game at once with it; Deck16 asks before.
/// Elsewhere Shift and Escape, as Escape alone belongs to the games' menus.
#[cfg(not(target_os = "macos"))]
fn keys() -> HotKey {
    HotKey::new(Some(Modifiers::SHIFT), Code::Escape)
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
pub fn on_keys(pressed: impl Fn() + Send + Sync + 'static) {
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            pressed();
        }
    }));
}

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
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_MOUSE, VK_RETURN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetForegroundWindow, GetWindowLongW,
        GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
        SetForegroundWindow, SetWindowPos, ShowWindow, GWL_STYLE, HWND_TOP, HWND_TOPMOST,
        SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE, WM_CLOSE,
        WM_SYSKEYDOWN, WM_SYSKEYUP, WS_CAPTION,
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
    /// Only the window manager could do that here.
    pub fn bring_forward(_: u32) -> bool {
        false
    }

    pub fn ask_to_close(process: u32) -> bool {
        std::process::Command::new("/bin/kill")
            .args(["-TERM", &process.to_string()])
            .status()
            .is_ok_and(|status| status.success())
    }
}

#[cfg(target_os = "macos")]
pub use system::hide;
pub use system::{ask_to_close, bring_forward};
#[cfg(windows)]
pub use system::{cover_again, covered_screen, in_front, is_open, show_message, straighten};
#[cfg(any(windows, target_os = "macos"))]
pub use system::{deck16_in_use, number_of, place_of, Place};
