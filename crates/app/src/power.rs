// SPDX-License-Identifier: GPL-3.0-only

//! The full power of the computer while a game runs.
//!
//! Linux desktops hold a laptop back in everyday use: one with an Intel
//! i7-8565U is kept at 12 watts and gets 25 with the profile "performance",
//! which in Unreal Championship is the step from 57 pictures a second to a
//! steady 60. Asked for here is only a hold on that profile, as the desktop
//! itself offers it: it ends with the game, or with Deck16, and what the
//! user has chosen is there again without anybody putting it back.

use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;
use std::path::Path;

const SERVICE: &str = "net.hadess.PowerProfiles";
const OBJECT: &str = "/net/hadess/PowerProfiles";
/// How long the service gets for an answer, in milliseconds.
const PATIENCE: i32 = 3000;

/// Holds the full power until it is dropped. `None` where nothing offers it,
/// and on battery, where the user's own choice counts for more.
pub struct Full {
    service: gio::DBusConnection,
    hold: u32,
}

impl Full {
    pub fn hold(game: &str) -> Option<Full> {
        if on_battery(Path::new("/sys/class/power_supply")) {
            return None;
        }
        let service = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()?;
        let words = (
            "performance",
            format!("A game is running: {game}"),
            "Deck16",
        );
        let answer = ask(&service, "HoldProfile", &words.to_variant())?;
        let (hold,) = answer.get::<(u32,)>()?;
        Some(Full { service, hold })
    }
}

impl Drop for Full {
    fn drop(&mut self) {
        let _ = ask(&self.service, "ReleaseProfile", &(self.hold,).to_variant());
    }
}

fn ask(service: &gio::DBusConnection, what: &str, words: &glib::Variant) -> Option<glib::Variant> {
    service
        .call_sync(
            Some(SERVICE),
            OBJECT,
            SERVICE,
            what,
            Some(words),
            None,
            gio::DBusCallFlags::NONE,
            PATIENCE,
            gio::Cancellable::NONE,
        )
        .ok()
}

/// Whether a laptop runs on its battery: it has a socket, and nothing comes
/// from it. A computer without a battery names no socket.
fn on_battery(supplies: &Path) -> bool {
    let read = |file: &Path| std::fs::read_to_string(file).unwrap_or_default();
    let sockets: Vec<bool> = std::fs::read_dir(supplies)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|supply| matches!(read(&supply.join("type")).trim(), "Mains" | "USB"))
        .map(|supply| read(&supply.join("online")).trim() == "1")
        .collect();
    !sockets.is_empty() && !sockets.contains(&true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_laptop_without_its_socket_runs_on_battery() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!on_battery(folder.path()));
        let supply = |name: &str, kind: &str, online: &str| {
            let place = folder.path().join(name);
            std::fs::create_dir_all(&place).unwrap();
            std::fs::write(place.join("type"), format!("{kind}\n")).unwrap();
            std::fs::write(place.join("online"), format!("{online}\n")).unwrap();
        };
        supply("BAT0", "Battery", "");
        assert!(!on_battery(folder.path()));
        supply("AC", "Mains", "0");
        assert!(on_battery(folder.path()));
        supply("ucsi", "USB", "1");
        assert!(!on_battery(folder.path()));
    }
}
