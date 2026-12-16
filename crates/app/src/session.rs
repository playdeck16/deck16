// SPDX-License-Identifier: GPL-3.0-only

//! The game Deck16 started, until it ends.

use serde::Serialize;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

/// How a game ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameEnd {
    pub game: String,
    pub seconds: u64,
    /// The program reported success.
    pub clean: bool,
}

#[derive(Default)]
struct Inner {
    running: bool,
    last: Option<GameEnd>,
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
        mut child: Child,
        at_end: impl FnOnce(&GameEnd) + Send + 'static,
    ) {
        session.lock().running = true;
        let session = session.clone();
        let game = game.to_owned();
        let started = Instant::now();
        std::thread::spawn(move || {
            let clean = child.wait().is_ok_and(|status| status.success());
            let end = GameEnd {
                game,
                seconds: started.elapsed().as_secs(),
                clean,
            };
            at_end(&end);
            let mut inner = session.lock();
            inner.running = false;
            inner.last = Some(end);
            session.ended.notify_all();
        });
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
            Session::begin(&session, "ut99", child, |_| {});
            let end = session.wait().unwrap();
            assert_eq!((end.game.as_str(), end.clean), ("ut99", clean));
        }
        assert_eq!(session.wait(), None);
    }
}
