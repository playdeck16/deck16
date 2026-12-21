// SPDX-License-Identifier: GPL-3.0-only

//! Fetches the real emulators and starts each one for a moment. Needs the
//! network and a screen, so it only runs when asked for:
//!
//! `DECK16_LIVE=<folder> DECK16_FILES=<file>:<file> cargo test -p deck16-core
//! --test emulators -- --ignored --nocapture`
//!
//! `DECK16_FILES` are games and system files; they are only read.

use deck16_core::emulator::{set_up, Consoles};
use deck16_core::install::Cancel;
use deck16_core::screen::Screen;
use std::path::PathBuf;
use std::time::Duration;

#[test]
#[ignore = "fetches and starts programs"]
fn each_emulator_is_fetched_and_starts() {
    let data = PathBuf::from(std::env::var_os("DECK16_LIVE").expect("DECK16_LIVE is missing"));
    let files: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("DECK16_FILES").unwrap_or_default()).collect();
    let mut consoles = Consoles::load(&data);
    println!("taken: {:?}", consoles.take(&files, None));
    Consoles::change(&data, |now| *now = consoles.clone()).unwrap();
    for state in consoles.titles(&data) {
        println!("{state:?}");
        if !state.complete() {
            continue;
        }
        let mut last = None;
        set_up(state.title, &data, &Cancel::default(), &mut |now| {
            if last != Some(now.step) {
                println!("  {:?} {}", now.step, now.overall);
                last = Some(now.step);
            }
        })
        .unwrap();
        let mut child = consoles
            .play(state.title, &data, Screen::Window, None, None)
            .unwrap();
        println!("  started as {}", child.id());
        std::thread::sleep(Duration::from_secs(15));
        let ended = child.try_wait().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(ended.is_none(), "{} ended at once: {ended:?}", state.title);
    }
}
