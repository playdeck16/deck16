// SPDX-License-Identifier: GPL-3.0-only

//! Keeps the pointer in the game.
//!
//! With two screens the pointer of a game that fills one of them can slip
//! onto the other. What the mouse does there the game does not hear of, and
//! a click lands in another program, which takes the keyboard as well. Not
//! every game holds the pointer, and with Wine not even those that ask for
//! it always get it. So Deck16 looks after it for all of them: whenever it
//! moves out, it is put back. That needs no permission. A click that is
//! faster lands on a pane nobody sees, which lies over the other screens and
//! takes nothing from the game.
//!
//! Only while the game is in front: Command and Tab, Command and Q, or the
//! controller lead out of it as ever. Control and Option let the pointer go
//! as well, until the next click into the game or until it comes to the front
//! again. And so does pushing on: a game may show nothing where its window
//! is, and nobody should have to know two keys to get away from there.

use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask};

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGWindowBounds, kCGWindowOwnerPID, CGAssociateMouseAndMouseCursorPosition, CGDirectDisplayID,
    CGDisplayBounds, CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID,
    CGGetActiveDisplayList, CGMouseButton, CGRectMakeWithDictionaryRepresentation,
    CGWarpMouseCursorPosition, CGWindowListCopyWindowInfo, CGWindowListOption,
};

use crate::game_window::{number_of, place_of, Place};
use crate::session::Session;

/// How often the window of the game is.
const LOOK: Duration = Duration::from_millis(150);
/// Smaller windows only say that the game is loading.
const SMALLEST: (f64, f64) = (640.0, 360.0);
/// So much of a screen a window covers that fills it: macOS keeps the strip
/// beside the camera for itself.
const FILLS: (f64, f64) = (0.98, 0.93);
/// How far inside a pointer comes back that has left. Were it right at the
/// edge, whoever leans the mouse against it would be out most of the time.
const INSIDE: f64 = 8.0;
/// How far from the edge a pointer nobody sees is put back to the middle.
const EDGE: f64 = 80.0;

/// Who pushes the pointer against the edge for this long is let through.
const THROUGH: Duration = Duration::from_millis(1500);
/// A push that rests for longer than this begins anew.
const RESTS: Duration = Duration::from_millis(400);

/// Games that only look at how the mouse moves. At the edge of a screen
/// that would come to an end, so their pointer is kept away from it.
fn only_moves(game: &str) -> bool {
    matches!(game, "uc" | "uc2")
}

fn right(area: CGRect) -> f64 {
    area.origin.x + area.size.width
}

fn bottom(area: CGRect) -> f64 {
    area.origin.y + area.size.height
}

fn middle(area: CGRect) -> CGPoint {
    CGPoint {
        x: area.origin.x + area.size.width / 2.0,
        y: area.origin.y + area.size.height / 2.0,
    }
}

fn holds(area: CGRect, at: CGPoint) -> bool {
    (area.origin.x..right(area)).contains(&at.x) && (area.origin.y..bottom(area)).contains(&at.y)
}

/// The screen a window fills. `None`: it is one among others.
fn screen_of(window: CGRect, screens: &[CGRect]) -> Option<CGRect> {
    screens.iter().copied().find(|screen| {
        holds(*screen, middle(window))
            && window.size.width >= screen.size.width * FILLS.0
            && window.size.height >= screen.size.height * FILLS.1
    })
}

/// Where the pointer has to go. `None`: it is fine where it is.
fn back(area: CGRect, at: CGPoint, only_moves: bool) -> Option<CGPoint> {
    if only_moves {
        return (!holds(within(area, EDGE), at)).then(|| middle(area));
    }
    let inner = within(area, INSIDE);
    let side = |at: f64, from: f64, to: f64, low: f64, high: f64| {
        if at < from {
            low
        } else if at >= to {
            high
        } else {
            at
        }
    };
    (!holds(area, at)).then(|| CGPoint {
        x: side(
            at.x,
            area.origin.x,
            right(area),
            inner.origin.x,
            right(inner),
        ),
        y: side(
            at.y,
            area.origin.y,
            bottom(area),
            inner.origin.y,
            bottom(inner),
        ),
    })
}

/// What is left of an area without a strip at every edge.
fn within(area: CGRect, strip: f64) -> CGRect {
    CGRect {
        origin: CGPoint {
            x: area.origin.x + strip,
            y: area.origin.y + strip,
        },
        size: CGSize {
            width: area.size.width - 2.0 * strip,
            height: area.size.height - 2.0 * strip,
        },
    }
}

fn screens() -> Vec<CGRect> {
    let mut ids: [CGDirectDisplayID; 16] = [0; 16];
    let mut count = 0;
    // SAFETY: there is room for as many as are asked for.
    unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut count) };
    let ids = &ids[..(count as usize).min(16)];
    ids.iter().map(|id| CGDisplayBounds(*id)).collect()
}

/// Whether there is a screen beside the one a game is on.
pub fn beside() -> bool {
    screens().len() >= 2
}

/// The largest window of a program that can be seen. Asking where windows
/// are needs no permission, only their names and pictures do.
fn window_of(process: u32) -> Option<CGRect> {
    let shown = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let all = CGWindowListCopyWindowInfo(shown, 0)?;
    // SAFETY: macOS documents a list of dictionaries with names as keys.
    let all: CFRetained<CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(all) };
    // SAFETY: names that macOS itself holds for good.
    let (owner, bounds) = unsafe { (kCGWindowOwnerPID, kCGWindowBounds) };
    all.iter()
        .filter(|window| {
            let of = window.get(owner);
            let of = of.and_then(|of| of.downcast_ref::<CFNumber>()?.as_i64());
            of == Some(i64::from(process))
        })
        .filter_map(|window| {
            let at = window.get(bounds)?;
            let mut area = CGRect::ZERO;
            // SAFETY: it is a dictionary, and `area` is there for writing.
            unsafe { CGRectMakeWithDictionaryRepresentation(at.downcast_ref(), &mut area) }
                .then_some(area)
        })
        .filter(|area| area.size.width >= SMALLEST.0 && area.size.height >= SMALLEST.1)
        .max_by(|a, b| {
            let size = |area: &CGRect| area.size.width * area.size.height;
            size(a).total_cmp(&size(b))
        })
}

fn put_back(to: CGPoint) {
    CGWarpMouseCursorPosition(to);
    // Else macOS holds the pointer for a moment after each such jump.
    CGAssociateMouseAndMouseCursorPosition(true);
}

/// Where the pointer belongs right now. In a window that is only up to the
/// game: many let the pointer out there on purpose, to reach what is beside
/// them. Those that take the mouse for themselves keep it there as well.
fn area_now(process: u32, only_moves: bool) -> Option<CGRect> {
    if !matches!(place_of(process), Place::InFront) {
        return None;
    }
    let screens = screens();
    // On the only screen there is nowhere to go but out of a window.
    if screens.len() < 2 && !only_moves {
        return None;
    }
    let window = window_of(number_of(process)?)?;
    screen_of(window, &screens).or(only_moves.then_some(window))
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether somebody may push through the edge of this game. The pointer
/// leaves a screen only while it is free, and that is in the menus: in a
/// fight a game takes the mouse from it. Not so the games that only look at
/// how the mouse moves, where every long turn is such a push, and a game
/// with a Wine that keeps the pointer at the edge of its window by itself.
fn lets_through(game: &str) -> bool {
    !only_moves(game) && deck16_core::wine::pointer_rests(game)
}

/// How long the pointer has been pushed against the edge.
#[derive(Clone, Copy, Default)]
struct Push {
    since: Option<Instant>,
    last: Option<Instant>,
}

impl Push {
    /// The pointer was out once more. `true`: for long enough to get through.
    fn again(&mut self, now: Instant) -> bool {
        let goes_on = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) <= RESTS);
        if !goes_on {
            self.since = Some(now);
        }
        self.last = Some(now);
        self.since
            .is_some_and(|since| now.saturating_duration_since(since) >= THROUGH)
    }
}

/// What the pointer is held to just now.
#[derive(Clone, Copy, Default)]
struct Fence {
    /// `None`: nothing, the game is not in front or fills no screen.
    area: Option<CGRect>,
    /// Control and Option were pressed, or somebody pushed through.
    let_go: bool,
    only_moves: bool,
    lets_through: bool,
    push: Push,
}

/// Puts the pointer back if it has left, and minds the keys that let it go.
fn guard(fence: &Mutex<Fence>) {
    let Fence {
        area,
        let_go,
        only_moves,
        lets_through,
        ..
    } = *lock(fence);
    let Some(area) = area else {
        return;
    };
    let Some(at) = CGEvent::new(None).map(|event| CGEvent::location(Some(&event))) else {
        return;
    };
    let state = CGEventSourceStateID::CombinedSessionState;
    let both = CGEventFlags::MaskControl | CGEventFlags::MaskAlternate;
    if CGEventSource::flags_state(state).contains(both) {
        lock(fence).let_go = true;
        return;
    }
    if let_go {
        // A click into the game takes the pointer again.
        if holds(area, at) && CGEventSource::button_state(state, CGMouseButton::Left) {
            lock(fence).let_go = false;
        }
        return;
    }
    if let Some(to) = back(area, at, only_moves) {
        let mut fence = lock(fence);
        if lets_through && fence.push.again(Instant::now()) {
            fence.let_go = true;
            fence.push = Push::default();
            return;
        }
        drop(fence);
        put_back(to);
    }
}

/// What macOS is asked to tell, taken back when the game has ended.
struct Monitor(Retained<AnyObject>);

// SAFETY: it is only handed from one closure on the main thread to the next.
unsafe impl Send for Monitor {}

/// Looks after the pointer until the game has ended.
///
/// macOS tells Deck16 whenever the mouse moves, also behind the game, and
/// that is when the pointer is looked at. Behind a game that macOS knows as
/// one, Deck16 hears of it up to a tenth of a second late, and a thread that
/// asked to wake after 4 ms slept 100 as well; the panes catch the clicks of
/// that time. Measured with UT2004 on a Mac with two screens.
pub fn watch(
    session: &Arc<Session>,
    game: &str,
    on_main: impl Fn(Box<dyn FnOnce() + Send>) + Send + 'static,
) {
    let fence = Arc::new(Mutex::new(Fence {
        only_moves: only_moves(game),
        lets_through: lets_through(game),
        ..Fence::default()
    }));
    let monitor = Arc::new(Mutex::new(None));
    {
        let (fence, monitor) = (fence.clone(), monitor.clone());
        on_main(Box::new(move || {
            // Asks nothing that could keep the main thread waiting.
            let moved = RcBlock::new(move |_: NonNull<NSEvent>| guard(&fence));
            let mask = NSEventMask::MouseMoved
                | NSEventMask::LeftMouseDragged
                | NSEventMask::RightMouseDragged
                | NSEventMask::OtherMouseDragged;
            *lock(&monitor) =
                NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &moved).map(Monitor);
        }));
    }
    let mut covered = None;
    while let Some(process) = session.process() {
        // Asking for the windows takes a while now and then; the pointer
        // does not wait for it, as it is looked after on the main thread.
        let area = objc2::rc::autoreleasepool(|_| area_now(process, only_moves(game)));
        let let_go = {
            let mut fence = lock(&fence);
            fence.area = area;
            if area.is_none() {
                fence.let_go = false;
            }
            fence.let_go
        };
        // Also in case a move was not told.
        guard(&fence);
        let now = area.filter(|_| !let_go);
        if now != covered {
            covered = now;
            on_main(Box::new(move || panes::lay(now)));
        }
        std::thread::sleep(LOOK);
    }
    lock(&fence).area = None;
    on_main(Box::new(move || {
        panes::lay(None);
        if let Some(Monitor(monitor)) = lock(&monitor).take() {
            // SAFETY: it is what macOS gave above, and is given up here.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }));
}

/// Panes over the screens beside the game. They take a click without
/// bringing Deck16 to the front, so the game keeps the keyboard.
mod panes {
    use super::{holds, middle};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackingStoreType, NSColor, NSPanel, NSScreen, NSStatusWindowLevel,
        NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_core_foundation::{CGPoint, CGRect};
    use std::cell::RefCell;

    thread_local! {
        static PANES: RefCell<Vec<Retained<NSPanel>>> = const { RefCell::new(Vec::new()) };
    }

    /// Lays them for a game in `area`, or takes them away. On the main
    /// thread.
    pub fn lay(area: Option<CGRect>) {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        PANES.with_borrow_mut(|panes| {
            for pane in panes.drain(..) {
                pane.orderOut(None);
            }
            let Some(area) = area else {
                return;
            };
            let screens = NSScreen::screens(main);
            // macOS counts upwards from the lower edge of the first screen.
            let zero = screens
                .firstObject()
                .map_or(0.0, |first| first.frame().size.height);
            let game = middle(area);
            let game = CGPoint {
                x: game.x,
                y: zero - game.y,
            };
            for screen in screens.iter().filter(|screen| !holds(screen.frame(), game)) {
                // SAFETY: a plain panel of this thread, which AppKit must not
                // release by itself as it is held here.
                let pane = unsafe {
                    let pane = NSPanel::initWithContentRect_styleMask_backing_defer(
                        NSPanel::alloc(main),
                        screen.frame(),
                        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                        NSBackingStoreType::Buffered,
                        false,
                    );
                    pane.setReleasedWhenClosed(false);
                    pane
                };
                pane.setOpaque(false);
                pane.setHasShadow(false);
                pane.setBackgroundColor(Some(&NSColor::clearColor()));
                // Said outright: a window without a picture lets clicks
                // through otherwise.
                pane.setIgnoresMouseEvents(false);
                pane.setHidesOnDeactivate(false);
                pane.setLevel(NSStatusWindowLevel + 1);
                pane.setCollectionBehavior(
                    NSWindowCollectionBehavior::CanJoinAllSpaces
                        | NSWindowCollectionBehavior::Stationary
                        | NSWindowCollectionBehavior::IgnoresCycle
                        | NSWindowCollectionBehavior::FullScreenAuxiliary,
                );
                pane.orderFrontRegardless();
                panes.push(pane);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: f64, y: f64, width: f64, height: f64) -> CGRect {
        CGRect {
            origin: CGPoint { x, y },
            size: CGSize { width, height },
        }
    }
    const fn at(x: f64, y: f64) -> CGPoint {
        CGPoint { x, y }
    }
    const BOOK: CGRect = area(0.0, 0.0, 1728.0, 1117.0);
    const DESK: CGRect = area(1728.0, 0.0, 1920.0, 1080.0);

    #[test]
    fn a_game_that_fills_a_screen_is_known() {
        let screens = [BOOK, DESK];
        assert_eq!(screen_of(DESK, &screens), Some(DESK));
        // Below the camera.
        let below = area(0.0, 33.0, 1728.0, 1084.0);
        assert_eq!(screen_of(below, &screens), Some(BOOK));
        let window = area(300.0, 100.0, 1280.0, 748.0);
        assert_eq!(screen_of(window, &screens), None);
    }

    #[test]
    fn the_pointer_comes_back_where_it_left() {
        assert_eq!(back(DESK, at(1728.0, 500.0), false), None);
        assert_eq!(back(DESK, at(3647.9, 500.0), false), None);
        let left = back(DESK, at(1700.0, 500.0), false);
        assert_eq!(left, Some(at(1736.0, 500.0)));
        let book = back(BOOK, at(1900.0, 20.0), false);
        assert_eq!(book, Some(at(1720.0, 20.0)));
    }

    #[test]
    fn who_goes_on_pushing_gets_through() {
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        let mut push = Push::default();
        // Against the edge without a rest, as a mouse tells it.
        let through: Vec<u64> = (0..=1600)
            .step_by(100)
            .filter(|ms| push.again(after(*ms)))
            .collect();
        assert_eq!(through, [1500, 1600]);
        // Touching the edge now and then lets nobody through.
        let mut push = Push::default();
        assert!((0..=6000).step_by(500).all(|ms| !push.again(after(ms))));
        // A rest, and it begins anew.
        let mut push = Push::default();
        assert!(!push.again(after(0)));
        assert!(!push.again(after(300)));
        assert!(!push.again(after(1200)));
        assert!(!push.again(after(1500)));
        assert!(!push.again(after(2700)));
        assert!(!push.again(after(3000)));
    }

    #[test]
    fn a_long_turn_is_no_push() {
        assert!(!lets_through("uc"));
        assert!(!lets_through("uc2"));
        // Made for the Mac, or in an emulator: they take the mouse themselves.
        assert!(lets_through("ut2004"));
        assert!(lets_through("ut3ps3"));
    }

    #[test]
    fn a_pointer_nobody_sees_stays_away_from_the_edge() {
        assert_eq!(back(DESK, at(2000.0, 500.0), true), None);
        let home = Some(at(2688.0, 540.0));
        assert_eq!(back(DESK, at(1760.0, 500.0), true), home);
        assert_eq!(back(DESK, at(1600.0, 500.0), true), home);
    }
}
