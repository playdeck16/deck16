// SPDX-License-Identifier: GPL-3.0-only

//! Back to the game, or out of it: what Deck16 can do with a running game.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::cell::RefCell;

/// Shift and Escape. Escape alone belongs to the games' own menus.
fn keys() -> HotKey {
    HotKey::new(Some(Modifiers::SHIFT), Code::Escape)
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
pub fn watch_keys(running: impl Fn() -> bool, pressed: impl Fn()) {
    use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID};
    const ESCAPE: u16 = 53;
    let state = CGEventSourceStateID::CombinedSessionState;
    let mut before = false;
    while running() {
        std::thread::sleep(std::time::Duration::from_millis(40));
        let now = CGEventSource::key_state(state, ESCAPE)
            && CGEventSource::flags_state(state).contains(CGEventFlags::MaskShift);
        if now && !before {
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
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};

    fn app(process: u32) -> Option<objc2::rc::Retained<NSRunningApplication>> {
        NSRunningApplication::runningApplicationWithProcessIdentifier(process.try_into().ok()?)
    }

    pub fn bring_forward(process: u32) -> bool {
        app(process).is_some_and(|app| {
            app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
        })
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

#[cfg(target_os = "macos")]
pub use system::hide;
pub use system::{ask_to_close, bring_forward};
