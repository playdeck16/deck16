// SPDX-License-Identifier: GPL-3.0-only

//! The system's own window for choosing the images of original discs.

use std::io;
use std::path::PathBuf;
use tauri::WebviewWindow;

/// Nothing was chosen if the answer is empty.
#[cfg(target_os = "macos")]
pub fn discs(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    mac::choose(window, prompt, &[c"iso"], false)
}

/// Any files or folders, several at once.
#[cfg(target_os = "macos")]
pub fn any(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    mac::choose(window, prompt, &[], true)
}

/// How long the last window for choosing took to be asked for, counted
/// from the call, in milliseconds, and whether the app heard the clicks in
/// it: for the log.
pub fn last_time() -> (u64, bool) {
    #[cfg(target_os = "macos")]
    return (
        mac::WAITED.load(std::sync::atomic::Ordering::Relaxed),
        mac::HEARS_CLICKS.load(std::sync::atomic::Ordering::Relaxed),
    );
    #[cfg(not(target_os = "macos"))]
    (0, false)
}

/// Gets the window for choosing ready before anyone asks for it, where that
/// saves a wait.
pub fn warm(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    mac::warm(window);
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// The panel of macOS, in the app itself. It used to be asked for through a
/// script in a process of its own: that took seconds to appear, and the
/// window stayed free meanwhile, so a second click brought a second panel.
///
/// Making a panel takes macOS up to half a second, so one is made soon after
/// the start and kept. It comes down from the top of the window as a sheet:
/// a panel of its own took a second or two to appear over a window that
/// covers the screen.
#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, NSObject};
    use objc2::{define_class, msg_send, sel, ClassType};
    use std::ffi::{c_char, CStr, CString};
    use std::io;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use tauri::WebviewWindow;

    /// One panel at a time, whatever asks.
    static OPEN: AtomicBool = AtomicBool::new(false);
    /// The one panel, kept for good. Only the main thread touches it.
    static PANEL: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());
    pub static WAITED: AtomicU64 = AtomicU64::new(0);

    /// When the button of the mouse last went down in the panel, in
    /// milliseconds of `now`, and the how-manieth click in a row that was.
    static PRESSED: AtomicU64 = AtomicU64::new(0);
    static CLICKS: AtomicU64 = AtomicU64::new(0);
    /// Whether the app hears of the clicks in the panel at all. The panel is
    /// drawn by a process of the system, so that is not a given.
    pub static HEARS_CLICKS: AtomicBool = AtomicBool::new(false);
    /// When the selection in the panel last changed.
    static SELECTED: AtomicU64 = AtomicU64::new(0);

    fn now() -> u64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        // Never 0: that means "not yet".
        START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
    }

    /// Whether a folder was just clicked twice, not chosen with the button.
    fn clicked_twice(pause: u64) -> bool {
        // 0 is "not yet", which is not "just now".
        let within = |then: &AtomicU64, span: u64| {
            let then = then.load(Ordering::Relaxed);
            then != 0 && now().saturating_sub(then) < span
        };
        if HEARS_CLICKS.load(Ordering::Relaxed) {
            CLICKS.load(Ordering::Relaxed) >= 2 && within(&PRESSED, 800)
        } else {
            // The first click chose it, the second came right after. Whoever
            // has set a long pause still gets to the button in half a second.
            within(&SELECTED, pause.min(500))
        }
    }

    define_class!(
        // SAFETY: `NSObject` asks nothing of its subclasses, and this one
        // has no `Drop`.
        #[unsafe(super(NSObject))]
        #[name = "Deck16FileChooser"]
        struct Chooser;

        /// What the panel asks while it is open. A folder can be chosen,
        /// with a click and the button. Clicked twice it opens, as it does
        /// everywhere: the panel takes that for a choice in some of its
        /// views, and the whole folder was searched at once.
        impl Chooser {
            #[unsafe(method(panelSelectionDidChange:))]
            fn selection_changed(&self, _panel: *mut AnyObject) {
                SELECTED.store(now(), Ordering::Relaxed);
            }

            #[unsafe(method(panel:validateURL:error:))]
            fn validate(
                &self,
                panel: *mut AnyObject,
                place: *mut AnyObject,
                _error: *mut *mut AnyObject,
            ) -> bool {
                // SAFETY: the panel hands out itself and a living `NSURL`,
                // or nothing, on the main thread.
                unsafe { may_choose(panel, place) }
            }
        }
    );

    /// Whether this may be the choice. Not a folder that was clicked twice:
    /// that one is opened in the panel instead.
    ///
    /// # Safety
    /// `panel` must be the panel and `place` a living `NSURL`, or null, and
    /// this the main thread.
    unsafe fn may_choose(panel: *mut AnyObject, place: *mut AnyObject) -> bool {
        if panel.is_null() || place.is_null() {
            return true;
        }
        // SAFETY: as promised by the caller; the messages are public.
        unsafe {
            let Some(path) = path_of(place) else {
                return true;
            };
            let program = path.extension().is_some_and(|ending| ending == "app");
            if program || !path.is_dir() {
                return true;
            }
            let pause: f64 = match AnyClass::get(c"NSEvent") {
                Some(events) => msg_send![events, doubleClickInterval],
                None => 0.5,
            };
            if !clicked_twice((pause * 1000.0) as u64) {
                return true;
            }
            let _: () = msg_send![panel, setDirectoryURL: place];
            // Not again for the same two clicks.
            CLICKS.store(0, Ordering::Relaxed);
            SELECTED.store(0, Ordering::Relaxed);
            false
        }
    }

    /// The path of an `NSURL`.
    ///
    /// # Safety
    /// `place` must be a living `NSURL`.
    unsafe fn path_of(place: *mut AnyObject) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        // SAFETY: public messages of Foundation.
        unsafe {
            let path: *mut AnyObject = msg_send![place, path];
            if path.is_null() {
                return None;
            }
            let name: *const c_char = msg_send![path, UTF8String];
            if name.is_null() {
                return None;
            }
            let bytes = CStr::from_ptr(name).to_bytes();
            Some(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
        }
    }

    /// Lets the panel ask the app about choices, and listens for the clicks
    /// in it. Both are kept as long as the panel, which is for good.
    ///
    /// # Safety
    /// `panel` must be the living panel, and this the main thread.
    unsafe fn watch(panel: *mut AnyObject) {
        // SAFETY: public messages of AppKit, with their documented types.
        unsafe {
            let chooser: Retained<Chooser> = msg_send![Chooser::class(), new];
            let chooser = Retained::into_raw(chooser);
            let _: () = msg_send![panel, setDelegate: chooser];
            let Some(events) = AnyClass::get(c"NSEvent") else {
                return;
            };
            let panel = panel as usize;
            let listen = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
                if !event.is_null() {
                    let window: *mut AnyObject = msg_send![event, window];
                    if window as usize == panel {
                        let clicks: isize = msg_send![event, clickCount];
                        HEARS_CLICKS.store(true, Ordering::Relaxed);
                        CLICKS.store(clicks.max(0) as u64, Ordering::Relaxed);
                        PRESSED.store(now(), Ordering::Relaxed);
                    }
                }
                event
            });
            // 2 is the mask of the left button going down.
            let monitor: *mut AnyObject = msg_send![
                events,
                addLocalMonitorForEventsMatchingMask: 2u64,
                handler: &*listen
            ];
            if !monitor.is_null() {
                let _: *mut AnyObject = msg_send![monitor, retain];
            }
        }
    }

    pub fn warm(window: &WebviewWindow) {
        let window = window.clone();
        std::thread::spawn(move || {
            // After the first pictures: making it holds the main thread.
            std::thread::sleep(Duration::from_millis(1500));
            let _ = window.run_on_main_thread(|| {
                // SAFETY: this is the main thread.
                unsafe { the_panel() };
            });
        });
    }

    /// Waits for the choice. `kinds` are endings of file names; none means
    /// every file. Never call this on the main thread: the panel runs there.
    pub fn choose(
        window: &WebviewWindow,
        prompt: &str,
        kinds: &'static [&'static CStr],
        many: bool,
    ) -> io::Result<Vec<PathBuf>> {
        if OPEN.swap(true, Ordering::SeqCst) {
            return Ok(Vec::new());
        }
        let asked = Instant::now();
        let prompt = CString::new(prompt.replace('\0', " ")).unwrap_or_default();
        let (answer, chosen) = mpsc::channel();
        let owner = window.clone();
        let shown = window.run_on_main_thread(move || {
            let sheet_of = owner
                .ns_window()
                .map_or(std::ptr::null_mut(), |window| window.cast());
            // SAFETY: this is the main thread, where panels belong, and the
            // window is the living one of Tauri, or none.
            unsafe { ask(&prompt, kinds, many, sheet_of, asked, answer) };
        });
        let chosen = match shown {
            // The sender is gone without an answer if there was no panel.
            Ok(()) => Ok(chosen.recv().unwrap_or_default()),
            Err(error) => Err(io::Error::other(error)),
        };
        OPEN.store(false, Ordering::SeqCst);
        chosen
    }

    /// The panel that is kept, made now if there is none yet.
    ///
    /// # Safety
    /// This must be the main thread.
    unsafe fn the_panel() -> *mut AnyObject {
        let kept = PANEL.load(Ordering::Relaxed);
        if !kept.is_null() {
            return kept;
        }
        let Some(panels) = AnyClass::get(c"NSOpenPanel") else {
            return kept;
        };
        // SAFETY: public messages of AppKit. `retain` keeps the panel past
        // the pool of this turn, for as long as the app runs.
        unsafe {
            let panel: *mut AnyObject = msg_send![panels, openPanel];
            if !panel.is_null() {
                let _: *mut AnyObject = msg_send![panel, retain];
                PANEL.store(panel, Ordering::Relaxed);
                watch(panel);
            }
            panel
        }
    }

    /// Shows the panel and sends what was chosen when it is closed.
    ///
    /// # Safety
    /// This must be the main thread, and `window` a living `NSWindow` or null.
    unsafe fn ask(
        prompt: &CStr,
        kinds: &[&CStr],
        many: bool,
        window: *mut AnyObject,
        asked: Instant,
        answer: mpsc::Sender<Vec<PathBuf>>,
    ) {
        // SAFETY: as promised by the caller; the messages are public ones
        // of AppKit, with the arguments and results they are documented with.
        unsafe {
            let panel = panel(prompt, kinds, many);
            if panel.is_null() {
                return;
            }
            // 1 is the answer of the button that opens.
            let read = move |answered: isize| {
                let _ = answer.send(if answered == 1 {
                    chosen(panel)
                } else {
                    Vec::new()
                });
            };
            let has_sheet: *mut AnyObject = if window.is_null() {
                window
            } else {
                msg_send![window, attachedSheet]
            };
            let waited = || WAITED.store(asked.elapsed().as_millis() as u64, Ordering::Relaxed);
            CLICKS.store(0, Ordering::Relaxed);
            SELECTED.store(0, Ordering::Relaxed);
            if window.is_null() || !has_sheet.is_null() {
                waited();
                let answered: isize = msg_send![panel, runModal];
                read(answered);
            } else {
                let block = RcBlock::new(read);
                let _: () = msg_send![
                    panel,
                    beginSheetModalForWindow: window,
                    completionHandler: &*block
                ];
                waited();
            }
        }
    }

    /// The panel, set up for this choice and not yet shown.
    ///
    /// # Safety
    /// This must be the main thread.
    unsafe fn panel(prompt: &CStr, kinds: &[&CStr], many: bool) -> *mut AnyObject {
        let (Some(texts), Some(lists)) =
            (AnyClass::get(c"NSString"), AnyClass::get(c"NSMutableArray"))
        else {
            return std::ptr::null_mut();
        };
        // SAFETY: all messages are public ones of AppKit and Foundation, with
        // the arguments and results they are documented with.
        unsafe {
            let text = |of: &CStr| -> *mut AnyObject {
                msg_send![texts, stringWithUTF8String: of.as_ptr()]
            };
            let panel = the_panel();
            if panel.is_null() {
                return panel;
            }
            let _: () = msg_send![panel, setCanChooseFiles: true];
            let _: () = msg_send![panel, setCanChooseDirectories: many];
            let _: () = msg_send![panel, setAllowsMultipleSelection: many];
            let _: () = msg_send![panel, setResolvesAliases: true];
            let message = text(prompt);
            if !message.is_null() {
                let _: () = msg_send![panel, setMessage: message];
            }
            // The panel is the same every time: no kinds means all again.
            let knows_kinds: bool =
                msg_send![panel, respondsToSelector: sel!(setAllowedFileTypes:)];
            if knows_kinds {
                let endings: *mut AnyObject = if kinds.is_empty() {
                    std::ptr::null_mut()
                } else {
                    msg_send![lists, array]
                };
                for kind in kinds {
                    let ending = text(kind);
                    if !endings.is_null() && !ending.is_null() {
                        let _: () = msg_send![endings, addObject: ending];
                    }
                }
                let _: () = msg_send![panel, setAllowedFileTypes: endings];
            }
            panel
        }
    }

    /// What was chosen in a panel.
    ///
    /// # Safety
    /// `panel` must be a living `NSOpenPanel`, and this the main thread.
    unsafe fn chosen(panel: *mut AnyObject) -> Vec<PathBuf> {
        // SAFETY: as above.
        unsafe {
            let places: *mut AnyObject = msg_send![panel, URLs];
            if places.is_null() {
                return Vec::new();
            }
            let count: usize = msg_send![places, count];
            let mut chosen = Vec::with_capacity(count);
            for at in 0..count {
                let place: *mut AnyObject = msg_send![places, objectAtIndex: at];
                if !place.is_null() {
                    chosen.extend(path_of(place));
                }
            }
            chosen
        }
    }
}

#[cfg(target_os = "linux")]
pub fn any(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(window, prompt, &[])
}

#[cfg(windows)]
pub fn any(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(window, prompt, "*.*")
}

#[cfg(target_os = "linux")]
pub fn discs(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(window, prompt, &["*.iso", "*.ISO", "*.img", "*.IMG"])
}

/// The window the desktop itself has for this. Files alone, several at once;
/// a whole folder is dropped onto the window of Deck16 instead, for no such
/// window lets one choose both.
#[cfg(target_os = "linux")]
fn choose(
    window: &WebviewWindow,
    prompt: &str,
    kinds: &'static [&'static str],
) -> io::Result<Vec<PathBuf>> {
    use gtk::prelude::*;
    let (tell, told) = std::sync::mpsc::channel();
    let (above, title) = (window.clone(), prompt.to_owned());
    window
        .run_on_main_thread(move || {
            let above = above.gtk_window().ok();
            let panel = gtk::FileChooserNative::new(
                Some(&title),
                above.as_ref(),
                gtk::FileChooserAction::Open,
                None,
                None,
            );
            panel.set_select_multiple(true);
            if !kinds.is_empty() {
                let filter = gtk::FileFilter::new();
                filter.set_name(Some("ISO, IMG"));
                for kind in kinds {
                    filter.add_pattern(kind);
                }
                panel.add_filter(filter);
            }
            let chosen = match panel.run() {
                gtk::ResponseType::Accept => panel.filenames(),
                _ => Vec::new(),
            };
            panel.destroy();
            let _ = tell.send(chosen);
        })
        .map_err(io::Error::other)?;
    told.recv().map_err(io::Error::other)
}

/// The same for a game nobody may offer: discs, a setup or an archive.
#[cfg(not(windows))]
pub fn own(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    any(window, prompt)
}

#[cfg(windows)]
pub fn own(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(
        window,
        prompt,
        "*.iso;*.img;*.bin;*.mdf;*.cue;*.rar;*.zip;*.7z;*.tar;*.gz;*.tgz;*.xz;*.bz2;*.r00;*.001;*.exe",
    )
}

#[cfg(windows)]
pub fn discs(window: &WebviewWindow, prompt: &str) -> io::Result<Vec<PathBuf>> {
    choose(window, prompt, "*.iso;*.img")
}

/// Nothing was chosen if the answer is empty. Several files can be chosen,
/// because some games came on several discs.
#[cfg(windows)]
fn choose(window: &WebviewWindow, prompt: &str, kinds: &str) -> io::Result<Vec<PathBuf>> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    let title: Vec<u16> = prompt.encode_utf16().chain([0]).collect();
    let kinds: Vec<u16> = format!("{kinds}\0{kinds}\0\0").encode_utf16().collect();
    let mut names = vec![0u16; 32 * 1024];
    // SAFETY: all texts end with a zero and outlive the call, and `names` has
    // the length that is given.
    let chosen = unsafe {
        let mut ask: OPENFILENAMEW = std::mem::zeroed();
        ask.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ask.hwndOwner = window
            .hwnd()
            .map_or(std::ptr::null_mut(), |owner| owner.0.cast());
        ask.lpstrFilter = kinds.as_ptr();
        ask.lpstrFile = names.as_mut_ptr();
        ask.nMaxFile = names.len() as u32;
        ask.lpstrTitle = title.as_ptr();
        ask.Flags = OFN_EXPLORER
            | OFN_ALLOWMULTISELECT
            | OFN_FILEMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ask) == 0 {
            return match CommDlgExtendedError() {
                0 => Ok(Vec::new()),
                code => Err(io::Error::other(format!("the file dialog failed: {code}"))),
            };
        }
        names
    };
    Ok(paths(&chosen))
}

/// The answer of the Windows dialog: one path, or a folder and then the names
/// of the files in it. Each ends with a zero, the whole with another one.
#[cfg(any(windows, test))]
fn paths(answer: &[u16]) -> Vec<PathBuf> {
    let parts: Vec<String> = answer
        .split(|c| *c == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    match parts.as_slice() {
        [folder, names @ ..] if !names.is_empty() => names
            .iter()
            .map(|name| PathBuf::from(folder).join(name))
            .collect(),
        one => one.iter().map(PathBuf::from).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_or_several_in_a_folder() {
        let read = |text: &str| paths(&text.encode_utf16().collect::<Vec<_>>());
        assert!(read("\0\0").is_empty());
        assert_eq!(read("/d/a.iso\0\0\0"), [PathBuf::from("/d/a.iso")]);
        let folder = PathBuf::from("/d");
        assert_eq!(
            read("/d\0a b.iso\0c.iso\0\0"),
            [folder.join("a b.iso"), folder.join("c.iso")]
        );
    }
}
