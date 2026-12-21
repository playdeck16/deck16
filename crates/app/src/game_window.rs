// SPDX-License-Identifier: GPL-3.0-only

//! Back to the game, or out of it: what Deck16 can do with a running game.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::RefCell;

/// What ends every program of the system: on a Mac Command and Q. Wine and
/// the emulators would end a game at once with it; Deck16 asks before.
/// Elsewhere Shift and Escape, as Escape alone belongs to the games' menus.
fn keys() -> HotKey {
    if cfg!(target_os = "macos") {
        HotKey::new(Some(Modifiers::META), Code::KeyQ)
    } else {
        HotKey::new(Some(Modifiers::SHIFT), Code::Escape)
    }
}

thread_local! {
    /// Lives on the main thread, and only while a game is running: at other
    /// times the keys belong to whoever else wants them.
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

/// Looks at the keyboard itself while `running` says so, and calls `pressed`.
///
/// macOS reports no keys to other programs while a game has the screen for
/// itself, as Unreal Tournament does. Asking whether a key is down works all
/// the same, and needs no permission.
#[cfg(target_os = "macos")]
pub fn watch_keys(running: impl Fn() -> bool, in_front: impl Fn() -> bool, pressed: impl Fn()) {
    use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID};
    /// The key that carries Q on most keyboards. On others the system's own
    /// way, [`listen`], knows better.
    const Q: u16 = 12;
    let state = CGEventSourceStateID::CombinedSessionState;
    let mut before = false;
    while running() {
        std::thread::sleep(std::time::Duration::from_millis(40));
        let now = CGEventSource::key_state(state, Q)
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
        if let Some(old) = manager.take() {
            let _ = old.unregister(keys());
        }
        if !on {
            return true;
        }
        let Ok(new) = GlobalHotKeyManager::new() else {
            return false;
        };
        let works = new.register(keys()).is_ok();
        *manager = Some(new);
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
        let started = by_number(process);
        if started.as_deref().is_some_and(is_game) {
            return started;
        }
        let group = std::process::Command::new("/usr/bin/pgrep")
            .args(["-g", &process.to_string()])
            .output()
            .ok()?;
        String::from_utf8_lossy(&group.stdout)
            .lines()
            .filter_map(|line| by_number(line.trim().parse().ok()?))
            .find(|app| is_game(app))
            .or(started)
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
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
        SetForegroundWindow, ShowWindow, SW_RESTORE, WM_CLOSE,
    };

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
            // SAFETY: a window that is gone by now is only refused.
            unsafe {
                if IsIconic(window) != 0 {
                    ShowWindow(window, SW_RESTORE);
                }
                SetForegroundWindow(window) != 0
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

pub use system::{ask_to_close, bring_forward};
#[cfg(target_os = "macos")]
pub use system::{deck16_in_use, hide, number_of, place_of, Place};
