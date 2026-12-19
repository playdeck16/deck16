// SPDX-License-Identifier: GPL-3.0-only

//! The mouse for a game of a console that knew none: its motion becomes the
//! right stick, its buttons the triggers.
//!
//! Xenia on a Mac reads commands for the controller from a file while the
//! game runs, as lines are added to it. macOS tells Deck16 how the mouse
//! moves while another program is in front, without any permission; keys it
//! would not tell, but the emulator takes those itself.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{
    CGAssociateMouseAndMouseCursorPosition, CGEvent, CGEventFlags, CGEventSource,
    CGEventSourceStateID, CGWarpMouseCursorPosition,
};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

use crate::game_window::{place_of, Place};
use crate::session::Session;

/// How often the stick is laid anew: once for each picture of the game.
const EVERY: Duration = Duration::from_millis(16);
/// How long each command holds, in milliseconds. Longer than until the
/// next, so that the stick does not fall back in between.
const HOLD: u32 = 40;
/// Below this the game does not see the stick, in percent.
const DEAD: f64 = 14.0;
/// So many points of the mouse in one round push the stick all the way. The
/// game turns no faster than that.
const ALL: f64 = 11.5;
/// What is more is made up for in the rounds after, so that a quick turn
/// goes as far as the hand did. At most so many points: nobody wants the
/// view to run on for long.
const OWED: f64 = 60.0;
/// The game turns faster than the stick goes: half the stick is about a
/// third of the speed.
const BEND: f64 = 0.8;
/// How far the pointer may go before it is put back.
const LEASH: f64 = 10.0;

#[derive(Default)]
struct Hand {
    moved: (f64, f64),
    wheel: f64,
    fire: bool,
    other: bool,
    /// Where the pointer stays while the mouse belongs to the game. `None`:
    /// it does not yet.
    pointer: Option<CGPoint>,
    /// The game is the program in use.
    in_front: bool,
}

fn lock(hand: &Mutex<Hand>) -> MutexGuard<'_, Hand> {
    hand.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What is asked of macOS, taken back when the game has ended.
struct Monitor(Retained<AnyObject>);

// SAFETY: it is only handed from one closure on the main thread to the next.
unsafe impl Send for Monitor {}

fn pointer() -> Option<CGPoint> {
    let event = CGEvent::new(None)?;
    Some(CGEvent::location(Some(&event)))
}

fn put_back(to: CGPoint) {
    CGWarpMouseCursorPosition(to);
    // Else macOS holds the pointer for a moment after each such jump.
    CGAssociateMouseAndMouseCursorPosition(true);
}

/// Takes what the mouse does. On the main thread.
fn listen(hand: Arc<Mutex<Hand>>) -> Option<Monitor> {
    let heard = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: macOS hands out a living event for the time of this call.
        let event = unsafe { event.as_ref() };
        let mut hand = lock(&hand);
        if !hand.in_front {
            return;
        }
        match event.r#type() {
            NSEventType::LeftMouseDown if hand.pointer.is_none() => hand.pointer = pointer(),
            _ if hand.pointer.is_none() => {}
            NSEventType::LeftMouseDown => hand.fire = true,
            NSEventType::LeftMouseUp => hand.fire = false,
            NSEventType::RightMouseDown => hand.other = true,
            NSEventType::RightMouseUp => hand.other = false,
            NSEventType::ScrollWheel => hand.wheel += event.scrollingDeltaY(),
            _ => {
                hand.moved.0 += event.deltaX();
                hand.moved.1 += event.deltaY();
                if let (Some(now), Some(home)) = (pointer(), hand.pointer) {
                    if (now.x - home.x).hypot(now.y - home.y) > LEASH {
                        put_back(home);
                    }
                }
            }
        }
    });
    let all = NSEventMask::MouseMoved
        | NSEventMask::LeftMouseDragged
        | NSEventMask::RightMouseDragged
        | NSEventMask::LeftMouseDown
        | NSEventMask::LeftMouseUp
        | NSEventMask::RightMouseDown
        | NSEventMask::RightMouseUp
        | NSEventMask::ScrollWheel;
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(all, &heard).map(Monitor)
}

/// How far the stick goes for a way of the mouse, in percent. Leaves what
/// the stick cannot do in this round.
fn stick(moved: &mut f64) -> i32 {
    let now = moved.clamp(-ALL, ALL);
    *moved = (*moved - now).clamp(-OWED, OWED);
    if now.abs() < 0.2 {
        return 0;
    }
    let push = DEAD + (100.0 - DEAD) * (now.abs() / ALL).powf(BEND);
    (push * now.signum()).round() as i32
}

/// The commands for one round. `still`: the stick rests already.
fn commands(hand: &mut Hand, still: &mut bool) -> String {
    let (x, y) = (stick(&mut hand.moved.0), -stick(&mut hand.moved.1));
    let mut lines = String::new();
    if (x, y) != (0, 0) || !*still {
        lines += &format!("RS {x} {y} {HOLD}\n");
    }
    *still = (x, y) == (0, 0);
    if hand.fire {
        lines += &format!("RT {HOLD}\n");
    }
    if hand.other {
        lines += &format!("LT {HOLD}\n");
    }
    // One notch of the wheel is the next weapon or the one before.
    if hand.wheel.abs() >= 1.0 {
        lines += if hand.wheel < 0.0 { "RB\n" } else { "LB\n" };
        hand.wheel = 0.0;
    }
    lines
}

/// Plays with the mouse until the game has ended. `corner`: where the
/// pointer stays from the start, for a game on the full screen; in a window
/// the first click into it gives the mouse to the game.
pub fn play(
    session: &Session,
    file: &Path,
    corner: Option<CGPoint>,
    on_main: impl Fn(Box<dyn FnOnce() + Send>),
) {
    let hand = Arc::new(Mutex::new(Hand::default()));
    let monitor = Arc::new(Mutex::new(None));
    {
        let (hand, monitor) = (hand.clone(), monitor.clone());
        on_main(Box::new(move || {
            *monitor.lock().unwrap_or_else(|e| e.into_inner()) = listen(hand);
        }));
    }
    // Deck16 is behind the game, where macOS lets a program doze.
    let awake = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInteractive,
        &NSString::from_str("The mouse plays a game"),
    );
    let mut looked: Option<Instant> = None;
    let mut still = true;
    if let Ok(mut file) = OpenOptions::new().append(true).open(file) {
        while let Some(process) = session.process() {
            std::thread::sleep(EVERY);
            if looked.is_none_or(|at| at.elapsed() > Duration::from_millis(200)) {
                looked = Some(Instant::now());
                let in_front = matches!(place_of(process), Place::InFront);
                let mut hand = lock(&hand);
                if in_front != hand.in_front {
                    *hand = Hand {
                        in_front,
                        pointer: corner.filter(|_| in_front),
                        ..Hand::default()
                    };
                    if let Some(home) = hand.pointer {
                        put_back(home);
                    }
                }
            }
            // Control and Option give the mouse back.
            let state = CGEventSourceStateID::CombinedSessionState;
            let both = CGEventFlags::MaskControl | CGEventFlags::MaskAlternate;
            if CGEventSource::flags_state(state).contains(both) {
                lock(&hand).pointer = None;
            }
            let lines = commands(&mut lock(&hand), &mut still);
            if !lines.is_empty() && file.write_all(lines.as_bytes()).is_err() {
                break;
            }
        }
    }
    // SAFETY: it is what was begun above, and ends here.
    unsafe { NSProcessInfo::processInfo().endActivity(awake.as_ref()) };
    on_main(Box::new(move || {
        let monitor = monitor.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(Monitor(monitor)) = monitor {
            // SAFETY: it is what `listen` was given, and is given up here.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_moves_the_stick_and_lets_it_rest() {
        let mut hand = Hand {
            moved: (20.0, -2.0),
            fire: true,
            wheel: -3.0,
            ..Hand::default()
        };
        let mut still = true;
        let lines = commands(&mut hand, &mut still);
        assert_eq!(lines, "RS 100 35 40\nRT 40\nRB\n");
        hand.fire = false;
        // The rest of the quick turn.
        assert_eq!(commands(&mut hand, &mut still), "RS 82 0 40\n");
        assert_eq!(commands(&mut hand, &mut still), "RS 0 0 40\n");
        assert_eq!(commands(&mut hand, &mut still), "");
    }
}
