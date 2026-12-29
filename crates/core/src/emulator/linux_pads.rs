// SPDX-License-Identifier: GPL-3.0-only

//! The numbers of a controller's buttons on Linux.
//!
//! Flycast's own files for controllers name every button by a number. On a
//! Mac, SDL reads the common controllers itself and numbers them all alike;
//! that is what Deck16's files say. On Linux it takes them from the system,
//! in the order of the system's codes, which is another one for every
//! driver: what was Start opened the menu, and the cross did nothing.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const HAT_X: u32 = 0x10;
const HAT_LAST: u32 = 0x17;

/// What a button or a stick is called for a file: its number, or for the
/// cross of most controllers the number Flycast gives that direction.
pub(super) struct Numbers {
    buttons: [Option<u32>; 15],
    axes: [Option<u32>; 6],
    /// The triggers of a controller that only knows them pressed or not.
    triggers: [Option<u32>; 2],
}

/// Who made a controller. Their drivers differ in how they call the two
/// buttons to the left and at the top.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Maker {
    Microsoft,
    Sony,
    Nintendo,
}

impl Maker {
    /// By the name SDL gives the controller.
    fn of(name: &str) -> Maker {
        if name.starts_with("PS") {
            Maker::Sony
        } else if name.starts_with("Nintendo") {
            Maker::Nintendo
        } else {
            Maker::Microsoft
        }
    }

    fn vendor(self) -> &'static str {
        match self {
            Maker::Microsoft => "045e",
            Maker::Sony => "054c",
            Maker::Nintendo => "057e",
        }
    }

    /// What its driver usually has, for one that is not plugged in yet.
    fn usual(self) -> (BTreeSet<u32>, BTreeSet<u32>) {
        let mut keys: BTreeSet<u32> = [
            0x130, 0x131, 0x133, 0x134, 0x136, 0x137, 0x13a, 0x13b, 0x13c, 0x13d, 0x13e,
        ]
        .into();
        let mut axes: BTreeSet<u32> = [0, 1, 3, 4, 0x10, 0x11].into();
        if self != Maker::Microsoft {
            keys.extend([0x138, 0x139]);
        }
        if self == Maker::Nintendo {
            keys.insert(0x135);
        } else {
            axes.extend([2, 5]);
        }
        (keys, axes)
    }
}

impl Numbers {
    /// By the codes the system has for the buttons and the sticks.
    fn of(maker: Maker, keys: &BTreeSet<u32>, axes: &BTreeSet<u32>) -> Numbers {
        // SDL counts from here on first, then what lies below.
        const FIRST: u32 = 0x120;
        let ordered: Vec<u32> = keys
            .range(FIRST..)
            .chain(keys.range(..FIRST))
            .copied()
            .collect();
        let sticks: Vec<u32> = axes
            .iter()
            .filter(|axis| !(HAT_X..=HAT_LAST).contains(*axis))
            .copied()
            .collect();
        let button = |code: u32| place(&ordered, code);
        let axis = |code: u32| place(&sticks, code);
        // Flycast counts the ways of its first cross: up, down, left, right.
        let cross = |way: u32| axes.contains(&HAT_X).then_some(0x100 + way);
        // One over Bluetooth has its second stick where others have the
        // triggers, and those under the names of pedals.
        let pedals = axes.contains(&0x09) && axes.contains(&0x0a);
        let (x, y, left, right) = match pedals {
            true => (0x02, 0x05, 0x0a, 0x09),
            false => (0x03, 0x04, 0x02, 0x05),
        };
        let (west, north) = match maker {
            Maker::Microsoft => (0x133, 0x134),
            _ => (0x134, 0x133),
        };
        Numbers {
            buttons: [
                button(0x130),
                button(0x131),
                button(west),
                button(north),
                button(0x13a),
                button(0x13c),
                button(0x13b),
                button(0x13d),
                button(0x13e),
                button(0x136),
                button(0x137),
                cross(0).or(button(0x220)),
                cross(1).or(button(0x221)),
                cross(2).or(button(0x222)),
                cross(3).or(button(0x223)),
            ],
            axes: [axis(0), axis(1), axis(x), axis(y), axis(left), axis(right)],
            triggers: [button(0x138), button(0x139)],
        }
    }

    /// For the controller SDL calls so: as it is plugged in, or as its driver
    /// usually has it.
    pub(super) fn for_pad(name: &str) -> Numbers {
        let maker = Maker::of(name);
        let (keys, axes) =
            connected(Path::new("/sys/class/input"), maker).unwrap_or_else(|| maker.usual());
        Numbers::of(maker, &keys, &axes)
    }

    /// A file for Flycast with these numbers instead of those of a Mac.
    pub(super) fn laid_into(&self, text: &str) -> String {
        let mut analog = Vec::new();
        let mut digital = Vec::new();
        let mut rest = String::new();
        let mut section = "";
        for line in text.lines() {
            if line.starts_with('[') {
                section = line;
            }
            let bound = line
                .split_once(" = ")
                .filter(|(key, _)| key.starts_with("bind"))
                .and_then(|(_, bound)| bound.split_once(':'));
            match (section, bound) {
                ("[analog]", Some((from, to))) => {
                    let (number, way) = from.split_at(from.len().saturating_sub(1));
                    let Some(at) = number.parse::<usize>().ok().filter(|at| *at < 6) else {
                        continue;
                    };
                    if let Some(own) = self.axes[at] {
                        analog.push(format!("{own}{way}:{to}"));
                    } else if let Some(own) = at.checked_sub(4).and_then(|at| self.triggers[at]) {
                        digital.push(format!("{own}:{to}"));
                    }
                }
                ("[digital]", Some((from, to))) => {
                    let at = from.parse::<usize>().ok().filter(|at| *at < 15);
                    // Triggers that are buttons themselves need no second one.
                    let taken = to.starts_with("btn_trigger")
                        && digital.iter().any(|laid: &String| laid.ends_with(to));
                    if let Some(own) = at.and_then(|at| self.buttons[at]).filter(|_| !taken) {
                        digital.push(format!("{own}:{to}"));
                    }
                }
                ("[analog]" | "[digital]", None) => {}
                _ if line.starts_with("triggers = ") => {
                    let own: Vec<String> = self.axes[4..]
                        .iter()
                        .flatten()
                        .map(u32::to_string)
                        .collect();
                    if !own.is_empty() {
                        rest += &format!("triggers = {}\n", own.join(","));
                    }
                }
                _ => rest += &format!("{line}\n"),
            }
        }
        // It reads them up to the first number that is missing.
        let all = |lines: &[String]| -> String {
            lines
                .iter()
                .enumerate()
                .map(|(at, line)| format!("bind{at} = {line}\n"))
                .collect()
        };
        format!(
            "[analog]\n{}\n[digital]\n{}\n{rest}",
            all(&analog),
            all(&digital)
        )
    }
}

/// Whether the driver of the controller with this name calls the buttons at
/// the left and at the top by where they lie, not by what is written on them.
pub(super) fn named_by_place(name: &str) -> bool {
    placed(Path::new("/sys/class/input"), name)
}

fn placed(inputs: &Path, name: &str) -> bool {
    let entries = fs::read_dir(inputs).into_iter().flatten().flatten();
    entries
        .map(|entry| entry.path().join("device"))
        .any(|device| {
            let is = |file: &str, all: &[&str]| {
                fs::read_to_string(device.join(file)).is_ok_and(|text| all.contains(&text.trim()))
            };
            is("name", &[name]) && is("id/vendor", &["054c", "057e"])
        })
}

/// The codes of a controller of this maker that is plugged in.
fn connected(inputs: &Path, maker: Maker) -> Option<(BTreeSet<u32>, BTreeSet<u32>)> {
    fs::read_dir(inputs).ok()?.flatten().find_map(|entry| {
        let device = entry.path().join("device");
        let read = |file: &str| fs::read_to_string(device.join(file)).ok();
        if read("id/vendor")?.trim() != maker.vendor() {
            return None;
        }
        let keys = codes(&read("capabilities/key")?);
        let axes = codes(&read("capabilities/abs")?);
        // Its motion and its touchpad are devices of their own.
        (keys.contains(&0x130) && axes.contains(&0)).then_some((keys, axes))
    })
}

/// The codes in one of the system's lists: 64 to a word, the last ones first.
fn codes(list: &str) -> BTreeSet<u32> {
    let mut all = BTreeSet::new();
    for (at, word) in list.split_whitespace().rev().enumerate() {
        let word = u64::from_str_radix(word, 16).unwrap_or_default();
        let from = u32::try_from(at * 64).unwrap_or(u32::MAX);
        all.extend(
            (0..64)
                .filter(|bit| word >> bit & 1 == 1)
                .map(|bit| from + bit),
        );
    }
    all
}

fn place(all: &[u32], code: u32) -> Option<u32> {
    all.iter()
        .position(|own| *own == code)
        .and_then(|at| u32::try_from(at).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = "[analog]\nbind0 = 2-:btn_analog_left\nbind1 = 5+:btn_trigger_right\n\n\
        [digital]\nbind0 = 2:btn_x\nbind1 = 5:btn_menu\nbind2 = 6:btn_start\nbind3 = 11:btn_dpad1_up\n\n\
        [emulator]\ndead_zone = 15\ntriggers = 4,5\nversion = 4\n";

    #[test]
    fn a_controller_of_the_xbox_has_the_numbers_of_its_driver() {
        // As the system lists one of the Xbox 360.
        let keys = codes("7cdb000000000000 0 0 0 0");
        let axes = codes("3003f");
        assert_eq!((keys, axes), Maker::usual(Maker::Microsoft),);
        let (keys, axes) = Maker::usual(Maker::Microsoft);
        let laid = Numbers::of(Maker::Microsoft, &keys, &axes).laid_into(MAC);
        assert_eq!(
            laid,
            "[analog]\nbind0 = 3-:btn_analog_left\nbind1 = 5+:btn_trigger_right\n\n\
             [digital]\nbind0 = 2:btn_x\nbind1 = 8:btn_menu\nbind2 = 7:btn_start\n\
             bind3 = 256:btn_dpad1_up\n\n\
             [emulator]\ndead_zone = 15\ntriggers = 2,5\nversion = 4\n"
        );
    }

    #[test]
    fn triggers_that_are_buttons_stay_triggers() {
        let maker = Maker::of("Nintendo Switch Pro Controller");
        let (keys, axes) = maker.usual();
        let laid = Numbers::of(maker, &keys, &axes).laid_into(MAC);
        assert!(laid.contains("bind0 = 8:btn_trigger_right\n"), "{laid}");
        assert!(laid.contains(":btn_x\nbind2 = "), "{laid}");
        assert!(!laid.contains("triggers"), "{laid}");
    }

    #[test]
    fn what_is_plugged_in_counts() {
        let inputs = tempfile::tempdir().unwrap();
        let device = inputs.path().join("event3/device");
        fs::create_dir_all(device.join("id")).unwrap();
        fs::create_dir_all(device.join("capabilities")).unwrap();
        fs::write(device.join("id/vendor"), "054c\n").unwrap();
        fs::write(
            device.join("capabilities/key"),
            "7fdb000000000000 0 0 0 0\n",
        )
        .unwrap();
        fs::write(device.join("capabilities/abs"), "3003f\n").unwrap();
        fs::write(device.join("name"), "DualSense Wireless Controller\n").unwrap();
        assert!(placed(inputs.path(), "DualSense Wireless Controller"));
        assert!(!placed(inputs.path(), "Microsoft X-Box 360 pad"));
        assert!(connected(inputs.path(), Maker::Microsoft).is_none());
        assert_eq!(
            connected(inputs.path(), Maker::Sony),
            Some(Maker::Sony.usual())
        );
    }
}
