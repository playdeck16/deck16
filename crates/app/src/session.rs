// SPDX-License-Identifier: GPL-3.0-only

//! The game Deck16 started, until it ends.

use serde::Serialize;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use std::time::Instant;

const LOOK_EVERY: Duration = Duration::from_millis(100);

/// How a game ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameEnd {
    pub game: String,
    pub seconds: u64,
    /// The program reported success.
    pub clean: bool,
    /// It fell over with a program that had just been brought up to date,
    /// and the version before is still there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<deck16_core::versions::Offer>,
}

#[derive(Default)]
struct Inner {
    running: bool,
    /// The program, until its end was noticed.
    child: Option<Child>,
    /// The user wanted it to end, so any end is a good one.
    told_to_end: bool,
    /// How long it may take to end by itself.
    patience: Duration,
    last: Option<GameEnd>,
    /// An emulated console can be held while Deck16 asks something; a
    /// game on a server cannot.
    pausable: bool,
    /// It is held right now.
    paused: bool,
}

/// Follows one game at a time; more cannot be started.
#[derive(Default)]
pub struct Session {
    inner: Mutex<Inner>,
    ended: Condvar,
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Follows `child` until it ends, then calls `at_end`.
    pub fn begin(
        session: &Arc<Session>,
        game: &str,
        child: Child,
        patience: Duration,
        at_end: impl FnOnce(&mut GameEnd) + Send + 'static,
    ) {
        {
            let mut inner = session.lock();
            inner.running = true;
            inner.told_to_end = false;
            inner.patience = patience;
            inner.pausable = false;
            inner.paused = false;
            inner.child = Some(child);
        }
        let session = session.clone();
        let game = game.to_owned();
        let started = Instant::now();
        std::thread::spawn(move || {
            let clean = loop {
                // Looking now and then instead of waiting keeps the program
                // in reach for `end`.
                let status = session.lock().child.as_mut().map(Child::try_wait);
                match status {
                    Some(Ok(None)) => std::thread::sleep(LOOK_EVERY),
                    Some(Ok(Some(status))) => break status.success(),
                    _ => break false,
                }
            };
            let clean = clean || session.lock().told_to_end;
            let mut end = GameEnd {
                game,
                seconds: started.elapsed().as_secs(),
                clean,
                back: None,
            };
            at_end(&mut end);
            let mut inner = session.lock();
            inner.running = false;
            inner.child = None;
            inner.last = Some(end);
            session.ended.notify_all();
        });
    }

    /// The process of the running game.
    pub fn process(&self) -> Option<u32> {
        self.lock().child.as_ref().map(Child::id)
    }

    /// Says that the running game may be held while Deck16 asks something.
    pub fn may_pause(&self) {
        self.lock().pausable = true;
    }

    /// Holds the game where it is, if it may be held.
    pub fn pause(&self) {
        let mut inner = self.lock();
        let Some(process) = inner.child.as_ref().map(Child::id) else {
            return;
        };
        if inner.pausable && !inner.paused && signal(process, "-STOP") {
            inner.paused = true;
        }
    }

    /// Lets a held game go on.
    pub fn resume(&self) {
        let mut inner = self.lock();
        let Some(process) = inner.child.as_ref().map(Child::id) else {
            return;
        };
        if inner.paused {
            signal(process, "-CONT");
            inner.paused = false;
        }
    }

    /// Ends the game: first with `ask`, which gives it time to save its
    /// settings, then, if it does not react, without asking.
    pub fn end(&self, ask: impl FnOnce(u32) -> bool) {
        let Some(process) = self.process() else {
            return;
        };
        // A held game could not even hear the question.
        self.resume();
        let patience = {
            let mut inner = self.lock();
            inner.told_to_end = true;
            inner.patience
        };
        let asked = ask(process);
        let until = Instant::now() + if asked { patience } else { Duration::ZERO };
        loop {
            let mut inner = self.lock();
            // Another game may have been started meanwhile.
            let Some(child) = inner.child.as_mut().filter(|child| child.id() == process) else {
                return;
            };
            if Instant::now() >= until {
                let _ = child.kill();
                return;
            }
            drop(inner);
            std::thread::sleep(LOOK_EVERY);
        }
    }

    /// Waits until the game ends. `None` if none is running.
    pub fn wait(&self) -> Option<GameEnd> {
        let mut inner = self.lock();
        if !inner.running {
            return None;
        }
        while inner.running {
            inner = self
                .ended
                .wait(inner)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        inner.last.clone()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const PATIENCE: Duration = Duration::from_secs(5);
    use std::process::Command;

    #[test]
    fn the_end_of_a_game_is_noticed() {
        let session = Arc::new(Session::default());
        assert_eq!(session.wait(), None);
        for (program, clean) in [("sleep 0.2", true), ("sleep 0.2; exit 3", false)] {
            let child = Command::new("/bin/sh")
                .args(["-c", program])
                .spawn()
                .unwrap();
            Session::begin(&session, "ut99", child, PATIENCE, |_| {});
            let end = session.wait().unwrap();
            assert_eq!((end.game.as_str(), end.clean), ("ut99", clean));
        }
        assert_eq!(session.wait(), None);
    }

    #[test]
    fn a_game_can_be_ended() {
        let session = Arc::new(Session::default());
        session.end(|_| panic!("there is nothing to end"));
        let child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        Session::begin(&session, "ut99", child, PATIENCE, |_| {});
        // Cannot be asked, so it is not given any time.
        session.end(|_| false);
        let end = session.wait().unwrap();
        assert!(end.clean && end.seconds < 5);
        assert_eq!(session.process(), None);
    }
}

/// Holds a program or lets it go on. Only where the system can.
fn signal(process: u32, which: &str) -> bool {
    cfg!(unix)
        && std::process::Command::new("kill")
            .args([which, &process.to_string()])
            .status()
            .is_ok_and(|status| status.success())
}
