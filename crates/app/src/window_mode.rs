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
    /// A disc with a game went into the drive, or came out of it.
    Disc,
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
                    // The Explorer stays in front of the list of what was found.
                    #[cfg(windows)]
                    let _ = followed.set_focus();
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

/// The strip beside the camera at the top of a screen: the upper left corner
/// of that screen, the height of the strip and the size of the whole screen,
/// in the system's points.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct Camera {
    pub left: f64,
    pub top: f64,
    pub height: f64,
    pub width: f64,
    pub screen: f64,
}

#[cfg(not(target_os = "macos"))]
pub fn cameras<R: Runtime>(_: &WebviewWindow<R>) -> Vec<Camera> {
    Vec::new()
}

/// Every screen with a camera in it. Only the main thread may ask macOS.
#[cfg(target_os = "macos")]
pub fn cameras<R: Runtime>(window: &WebviewWindow<R>) -> Vec<Camera> {
    let (tell, told) = std::sync::mpsc::channel();
    let asked = window.run_on_main_thread(move || {
        let _ = tell.send(mac::cameras());
    });
    let long = std::time::Duration::from_secs(2);
    asked
        .ok()
        .and_then(|()| told.recv_timeout(long).ok())
        .unwrap_or_default()
}

/// The middle of the screen a game is laid on, in the points of the system,
/// while one is laid below the camera of a MacBook.
#[cfg(target_os = "macos")]
static LAID: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// Remembers the screen the game started next is laid on.
/// `None`: it takes care of the whole screen itself, or is in a window.
#[cfg(target_os = "macos")]
pub fn laid_at(screen: Option<deck16_core::screen::Area>) {
    if let Ok(mut laid) = LAID.lock() {
        *laid = screen.map(|screen| {
            let middle = |from: i32, long: u32| f64::from(from) + f64::from(long) / 2.0;
            (
                middle(screen.left, screen.width),
                middle(screen.top, screen.height),
            )
        });
    }
}

/// While such a game is in front, the menu bar beside the camera is covered
/// in black: it is a full screen, and nothing should shine above it.
#[cfg(target_os = "macos")]
pub fn cover_menu_bar(app: &tauri::AppHandle, on: bool) {
    let laid = LAID.lock().ok().and_then(|laid| *laid).filter(|_| on);
    let _ = app.run_on_main_thread(move || mac::cover_menu_bar(laid));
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
    use objc2::MainThreadOnly;
    use objc2_app_kit::{
        NSBackingStoreType, NSColor, NSScreen, NSStatusWindowLevel, NSWindow,
        NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};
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

    pub fn cameras() -> Vec<Camera> {
        let Some(main) = objc2::MainThreadMarker::new() else {
            return Vec::new();
        };
        let screens = NSScreen::screens(main);
        // macOS counts upwards from the lower edge of the first screen.
        let zero = screens
            .firstObject()
            .map_or(0.0, |first| first.frame().size.height);
        screens
            .iter()
            .filter_map(|screen| {
                let height = screen.safeAreaInsets().top;
                let frame = screen.frame();
                (height > 0.0).then_some(Camera {
                    left: frame.origin.x,
                    top: zero - frame.origin.y - frame.size.height,
                    // The menu bar beside it ends a point lower, and so does
                    // the room macOS gives a full screen.
                    height: height + 1.0,
                    width: frame.size.width,
                    screen: frame.size.height,
                })
            })
            .collect()
    }

    thread_local! {
        static COVER: std::cell::RefCell<Option<objc2::rc::Retained<NSWindow>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Lays a black strip over the menu bar of the screen with this place on
    /// it, if a camera is in that. `None` takes it away.
    pub fn cover_menu_bar(place: Option<(f64, f64)>) {
        let Some(main) = objc2::MainThreadMarker::new() else {
            return;
        };
        COVER.with_borrow_mut(|cover| {
            if let Some(old) = cover.take() {
                old.orderOut(None);
            }
            let Some((x, y)) = place else {
                return;
            };
            let Some(camera) = cameras().into_iter().find(|camera| {
                (camera.left..camera.left + camera.width).contains(&x)
                    && (camera.top..camera.top + camera.screen).contains(&y)
            }) else {
                return;
            };
            let zero = NSScreen::screens(main)
                .firstObject()
                .map_or(0.0, |first| first.frame().size.height);
            let strip = NSRect::new(
                NSPoint::new(camera.left, zero - camera.top - camera.height),
                NSSize::new(camera.width, camera.height),
            );
            // SAFETY: a plain window of this thread, which AppKit must not
            // release by itself as it is held here.
            let window = unsafe {
                let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(main),
                    strip,
                    NSWindowStyleMask::Borderless,
                    NSBackingStoreType::Buffered,
                    false,
                );
                window.setReleasedWhenClosed(false);
                window
            };
            window.setBackgroundColor(Some(&NSColor::blackColor()));
            window.setIgnoresMouseEvents(true);
            // One above the menu bar and what stands in it.
            window.setLevel(NSStatusWindowLevel + 1);
            window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
            window.orderFrontRegardless();
            *cover = Some(window);
        });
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
