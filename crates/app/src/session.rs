// SPDX-License-Identifier: GPL-3.0-only

//! The game Deck16 started, until it ends.

use serde::Serialize;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use std::time::Instant;

const LOOK_EVERY: Duration = Duration::from_millis(100);
/// How long a game may be away that ends and starts itself again.
const AWAY: Duration = Duration::from_secs(5);
/// The patience for an emulator that does not end when asked: RPCS3 plays on
/// behind Deck16 as if nothing had been said, or falls over if it is busy
/// with its first start, and macOS then shows a report of a crash. Long
/// enough for a save it is in the middle of; its games write theirs while
/// they run, not at the end.
pub const DEAF: Duration = Duration::from_secs(2);
/// How long a game that Deck16 has ended may still be there. Windows keeps a
/// program until its drivers let go of it, and that can take minutes.
const LINGERS: Duration = Duration::from_secs(3);

/// Finds the process such a game runs in now.
type Finder = Box<dyn Fn() -> Option<u32> + Send>;

/// How a game ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameEnd {
    pub game: String,
    pub seconds: u64,
    /// The program reported success.
    pub clean: bool,
    /// How the program left, for the log: its code, or the signal that ended
    /// it, and whether Deck16 had told it to end.
    #[serde(skip)]
    pub left: String,
    /// It fell over with a program that had just been brought up to date,
    /// and the version before is still there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<deck16_core::versions::Offer>,
    /// It fell over right at its start, and next time this draws it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drawn_by: Option<deck16_core::style::Renderer>,
    /// It fell over right at its start, and the next one goes without the
    /// graphics level chosen for it.
    pub plain: bool,
    /// It fell over in the middle, and its saves from before this start are
    /// still there.
    pub saves: bool,
    /// The recording it was to show, where it was left so soon that its
    /// picture may have stayed black: worth one more start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub again: Option<String>,
}

#[derive(Default)]
struct Inner {
    running: bool,
    /// The program, until its end was noticed.
    child: Option<Child>,
    /// The user wanted it to end, so any end is a good one.
    told_to_end: bool,
    /// It was ended without asking, and from then on it counts as over.
    over: Option<Instant>,
    /// How long it may take to end by itself.
    patience: Duration,
    last: Option<GameEnd>,
    /// When that was.
    last_at: Option<Instant>,
    /// An emulated console can be held while Deck16 asks something; a
    /// game on a server cannot.
    pausable: bool,
    /// What was started lasts, and the game in it starts itself anew: how
    /// the process it runs in now is found.
    anew: Option<Finder>,
    /// It is held right now.
    paused: bool,
    /// The screen it covered when Deck16 came to the front with its question.
    #[cfg(windows)]
    covered: Option<[i32; 4]>,
    /// It ends and starts itself again in between.
    finder: Option<Finder>,
    /// The process it runs in since it did.
    heir: Option<u32>,
}

impl Inner {
    fn process(&self) -> Option<u32> {
        self.heir.or_else(|| self.child.as_ref().map(Child::id))
    }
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
            inner.over = None;
            inner.patience = patience;
            inner.pausable = false;
            inner.anew = None;
            inner.paused = false;
            #[cfg(windows)]
            {
                inner.covered = None;
            }
            inner.finder = None;
            inner.heir = None;
            inner.child = Some(child);
        }
        let session = session.clone();
        let game = game.to_owned();
        let started = Instant::now();
        std::thread::spawn(move || {
            let status = loop {
                // Looking now and then instead of waiting keeps the program
                // in reach for `end`.
                let mut inner = session.lock();
                let over = inner.over.is_some_and(|over| Instant::now() >= over);
                let status = inner.child.as_mut().map(Child::try_wait);
                drop(inner);
                match status {
                    Some(Ok(None)) if over => break None,
                    Some(Ok(None)) => std::thread::sleep(LOOK_EVERY),
                    Some(Ok(Some(status))) => break Some(status),
                    _ => break None,
                }
            };
            let clean = status.is_some_and(|status| status.success());
            // What becomes of it after that nobody can tell.
            let heirs = session.follow_heirs();
            let told = session.lock().told_to_end;
            let over = session.lock().over.is_some();
            let mut left = match status {
                Some(status) => how_it_left(status),
                None if over => "still there after its end".to_owned(),
                None => "not seen".to_owned(),
            };
            if heirs {
                left.push_str(", then its successors");
            }
            if told {
                left.push_str(", told to end");
            }
            if over {
                left.push_str(", did not by itself");
            }
            let mut end = GameEnd {
                game,
                seconds: started.elapsed().as_secs(),
                clean: heirs || clean || told,
                left,
                back: None,
                drawn_by: None,
                plain: false,
                saves: false,
                again: None,
            };
            at_end(&mut end);
            let mut inner = session.lock();
            inner.running = false;
            inner.child = None;
            inner.heir = None;
            inner.last = Some(end);
            inner.last_at = Some(Instant::now());
            session.ended.notify_all();
        });
    }

    /// Whether a game has ended just now.
    #[cfg(windows)]
    pub fn ended_within(&self, time: Duration) -> bool {
        self.lock().last_at.is_some_and(|at| at.elapsed() < time)
    }

    /// The process of the running game.
    pub fn process(&self) -> Option<u32> {
        self.lock().process()
    }

    /// Says that the running game ends and starts itself again in between,
    /// and how its new process is found.
    pub fn comes_back(&self, finder: impl Fn() -> Option<u32> + Send + 'static) {
        self.lock().finder = Some(Box::new(finder));
    }

    /// Whether the running game is one of those.
    #[cfg(windows)]
    pub fn comes_again(&self) -> bool {
        self.lock().finder.is_some()
    }

    /// Follows such a game from one process to the next, until it stays
    /// away. `false` if it never came back.
    fn follow_heirs(&self) -> bool {
        let mut came_back = false;
        let mut seen = Instant::now();
        loop {
            {
                let mut inner = self.lock();
                let Some(found) = inner.finder.as_ref().map(|find| find()) else {
                    return came_back;
                };
                // Ended without asking, and Windows does not let it go.
                if inner.over.is_some_and(|over| Instant::now() >= over) {
                    return came_back;
                }
                if found.is_some() {
                    inner.heir = found;
                    came_back = true;
                    seen = Instant::now();
                } else if inner.told_to_end || seen.elapsed() >= AWAY {
                    return came_back;
                }
            }
            std::thread::sleep(LOOK_EVERY);
        }
    }

    /// Says that the running game ends and starts itself again in between,
    /// but that what Deck16 started lasts until the last of them is over.
    pub fn goes_on_anew(&self, finder: impl Fn() -> Option<u32> + Send + 'static) {
        self.lock().anew = Some(Box::new(finder));
    }

    /// Whether the running game is such a one. Looks for it as well, so that
    /// [`Session::process`] is the one it runs in now.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn starts_anew(&self) -> bool {
        let mut inner = self.lock();
        let Some(found) = inner.anew.as_ref().map(|find| find()) else {
            return false;
        };
        if found.is_some() && inner.running {
            inner.heir = found;
        }
        true
    }

    /// Says that the running game may be held while Deck16 asks something.
    pub fn may_pause(&self) {
        self.lock().pausable = true;
    }

    /// Notes which screen the game covered before it was left.
    #[cfg(windows)]
    pub fn note_covered(&self, covered: Option<[i32; 4]>) {
        self.lock().covered = covered;
    }

    #[cfg(windows)]
    pub fn covered(&self) -> Option<[i32; 4]> {
        self.lock().covered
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
    /// settings, then, if it does not react, without asking. On a Mac what was
    /// given [`DEAF`] is not asked at all.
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
        // Windows only closes its window, which it takes well.
        let unasked = cfg!(target_os = "macos") && patience == DEAF;
        let asked = unasked || ask(process);
        let until = Instant::now() + if asked { patience } else { Duration::ZERO };
        loop {
            let mut inner = self.lock();
            // Another game may have been started meanwhile.
            if !inner.running || inner.process() != Some(process) {
                return;
            }
            if Instant::now() >= until {
                // With what it has started, where the system knows that.
                deck16_core::emulator::port::end(process);
                if let Some(child) = inner.child.as_mut().filter(|child| child.id() == process) {
                    let _ = child.kill();
                }
                inner.over = Some(Instant::now() + LINGERS);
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
        for (program, clean, left) in [
            ("sleep 0.2", true, "code 0"),
            ("sleep 0.2; exit 3", false, "code 3"),
            // Ended from outside, as a program that hangs is.
            ("sleep 0.2; kill -9 $$", false, "signal 9"),
        ] {
            let child = Command::new("/bin/sh")
                .args(["-c", program])
                .spawn()
                .unwrap();
            Session::begin(&session, "ut99", child, PATIENCE, |_| {});
            let end = session.wait().unwrap();
            assert_eq!((end.game.as_str(), end.clean), ("ut99", clean));
            assert_eq!(end.left, left);
        }
        assert_eq!(session.wait(), None);
    }

    #[test]
    fn a_game_that_starts_itself_again_is_followed() {
        let session = Arc::new(Session::default());
        let child = Command::new("/bin/sleep").arg("0.2").spawn().unwrap();
        Session::begin(&session, "uc", child, PATIENCE, |_| {});
        let started = Instant::now();
        session.comes_back(move || {
            let now = started.elapsed().as_millis();
            (500..1500).contains(&now).then_some(4711)
        });
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(session.process(), Some(4711));
        let end = session.wait().unwrap();
        // So long it may be away before that counts as its end.
        assert!(end.clean && started.elapsed() >= AWAY);
        assert_eq!(session.process(), None);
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
        assert_eq!(end.left, "signal 9, told to end, did not by itself");
        assert_eq!(session.process(), None);
    }

    #[test]
    fn a_game_the_system_does_not_let_go_counts_as_over() {
        let session = Arc::new(Session::default());
        let child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let process = child.id();
        Session::begin(&session, "ut4", child, PATIENCE, |_| {});
        // As if its end had been to no avail.
        session.lock().over = Some(Instant::now() + LOOK_EVERY);
        let end = session.wait().unwrap();
        assert!(end.left.starts_with("still there") && end.seconds < 5);
        assert_eq!(session.process(), None);
        signal(process, "-KILL");
    }
}

/// How a program left, in words for the log.
fn how_it_left(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("signal {signal}");
        }
    }
    match status.code() {
        Some(code) => format!("code {code}"),
        None => "no code".to_owned(),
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
