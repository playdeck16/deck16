// SPDX-License-Identifier: GPL-3.0-only

//! Deck16 itself on the whole screen or in a window.
//!
//! On a Mac this is not the system's own fullscreen. That one puts the
//! window on a desktop of its own, where a game started from it cannot get
//! to fullscreen and stays in a window, and it leaves the strip beside the
//! camera black. Deck16 covers the screen instead and tells the interface
//! how much of the top the camera takes.

use crate::Shell;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::ipc::Channel;
use tauri::{DragDropEvent, Manager, Runtime, WebviewWindow, WindowEvent};

/// What the interface has to know about its window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct WindowState {
    pub fullscreen: bool,
    /// Height at the top that the camera interrupts.
    pub notch: f64,
    /// Height at the top with the system's window buttons on the content.
    pub title: f64,
}

/// News the app sends without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum News {
    Window(WindowState),
    /// The user pressed the keys for leaving the game.
    AskToLeave,
    /// A button of the controller went down while Deck16 is in front.
    Pad {
        button: crate::pad::PadButton,
    },
    /// The sound of the system goes another way, such as to headphones.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Sound,
    /// The user holds files over the window, and no longer does.
    FilesOver,
    FilesGone,
    /// The user dropped files onto the window.
    FilesDropped,
}

#[derive(Default)]
pub struct Mode {
    covers: AtomicBool,
    listener: Mutex<Option<Channel<News>>>,
}

impl Mode {
    pub fn send(&self, news: News) {
        if let Ok(listener) = self.listener.lock() {
            if let Some(listener) = &*listener {
                let _ = listener.send(news);
            }
        }
    }
}

pub fn is_fullscreen<R: Runtime>(window: &WebviewWindow<R>) -> bool {
    window
        .try_state::<Mode>()
        .is_some_and(|mode| mode.covers.load(Ordering::Relaxed))
        || window.is_fullscreen().unwrap_or(false)
}

pub fn set_fullscreen<R: Runtime>(window: &WebviewWindow<R>, full: bool) {
    #[cfg(target_os = "macos")]
    {
        window.state::<Mode>().covers.store(full, Ordering::Relaxed);
        let _ = window.set_simple_fullscreen(full);
        // The shadow comes with a fine line around the window.
        let _ = window.set_shadow(!full);
        let _ = window.set_focus();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window.set_fullscreen(full);
    tell(window);
}

/// Sends the interface the state of the window.
fn tell<R: Runtime>(window: &WebviewWindow<R>) {
    let asked = window.clone();
    let _ = window.run_on_main_thread(move || {
        let state = WindowState {
            fullscreen: is_fullscreen(&asked),
            ..edges(&asked)
        };
        asked.state::<Mode>().send(News::Window(state));
    });
}

/// From now on the interface hears about its window.
pub fn follow<R: Runtime>(window: &WebviewWindow<R>, listener: Channel<News>) {
    if let Ok(mut current) = window.state::<Mode>().listener.lock() {
        *current = Some(listener);
    }
    tell(window);
}

pub fn set_up<R: Runtime>(window: &WebviewWindow<R>) {
    window.manage(Mode::default());
    #[cfg(target_os = "macos")]
    mac::take_over_fullscreen(window);
    let followed = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::DragDrop(files) = event {
            let news = match files {
                DragDropEvent::Enter { paths, .. } if !paths.is_empty() => Some(News::FilesOver),
                DragDropEvent::Drop { paths, .. } if !paths.is_empty() => {
                    followed.state::<Shell>().note_dropped(paths.clone());
                    Some(News::FilesDropped)
                }
                DragDropEvent::Leave | DragDropEvent::Drop { .. } => Some(News::FilesGone),
                _ => None,
            };
            if let Some(news) = news {
                followed.state::<Mode>().send(news);
            }
        }
        if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            tell(&followed);
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn edges<R: Runtime>(_: &WebviewWindow<R>) -> WindowState {
    WindowState::default()
}

#[cfg(target_os = "macos")]
fn edges<R: Runtime>(window: &WebviewWindow<R>) -> WindowState {
    if is_fullscreen(window) {
        return WindowState {
            notch: mac::notch(window),
            ..WindowState::default()
        };
    }
    WindowState {
        title: 28.0,
        ..WindowState::default()
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::sel;
    use objc2_app_kit::NSWindow;
    use std::sync::OnceLock;

    /// The window buttons and the menu both end up here.
    static TOGGLE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    extern "C-unwind" fn toggle(_: &AnyObject, _: Sel, _: *mut AnyObject) {
        if let Some(toggle) = TOGGLE.get() {
            toggle();
        }
    }

    /// Runs `ask` with the native window. Only on the main thread.
    fn with_window<R: Runtime, T>(
        window: &WebviewWindow<R>,
        ask: impl FnOnce(&NSWindow) -> T,
    ) -> Option<T> {
        objc2::MainThreadMarker::new()?;
        let native = window.ns_window().ok()?.cast::<NSWindow>();
        // SAFETY: Tauri hands out its living window, and this is the main
        // thread, the only one that could close it.
        unsafe { native.as_ref() }.map(ask)
    }

    pub fn notch<R: Runtime>(window: &WebviewWindow<R>) -> f64 {
        with_window(window, |native| {
            native
                .screen()
                .map_or(0.0, |screen| screen.safeAreaInsets().top)
        })
        .unwrap_or_default()
    }

    /// Whatever asks the window for the system's fullscreen gets ours.
    pub fn take_over_fullscreen<R: Runtime>(window: &WebviewWindow<R>) {
        let target = window.clone();
        let _ = TOGGLE.set(Box::new(move || {
            set_fullscreen(&target, !is_fullscreen(&target));
        }));
        with_window(window, |native| {
            let class: &AnyClass = AsRef::<AnyObject>::as_ref(native).class();
            // SAFETY: `toggle` has the arguments and the result that the
            // method of this name has, which "v@:@" describes.
            unsafe {
                let action: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) = toggle;
                objc2::ffi::class_replaceMethod(
                    std::ptr::from_ref(class).cast_mut(),
                    sel!(toggleFullScreen:),
                    std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject), Imp>(
                        action,
                    ),
                    c"v@:@".as_ptr(),
                );
            }
        });
    }
}
