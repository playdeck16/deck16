// SPDX-License-Identifier: GPL-3.0-only

//! The graphics cards of a computer with Windows and how old their drivers
//! are. With an old one, or only the one that comes with Windows, the games
//! of Deck16 are slow or do not start at all, and nothing says why.

use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Card {
    pub name: String,
    pub driver: String,
    /// `2024-05-31`, if the driver says so.
    pub date: Option<String>,
    pub advice: Option<Advice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Advice {
    /// Windows makes do without the driver of the maker.
    Missing,
    Old,
}

/// From then on there is very likely a newer one, in years.
const OLD: i64 = 3;

pub fn cards() -> Vec<Card> {
    #[cfg(windows)]
    let found = crate::windows::graphics_drivers();
    #[cfg(not(windows))]
    let found = Vec::<[String; 3]>::new();
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let today = now.map_or(0, |since| since.as_secs() / 86_400) as i64;
    found
        .into_iter()
        .map(|[name, driver, date]| card(name, driver, &date, today))
        .collect()
}

/// Whether the pictures are drawn by what Intel builds into its processors,
/// and by nothing stronger. Known by the names: a measurement would take
/// longer and say less.
pub fn is_modest() -> bool {
    #[cfg(target_os = "linux")]
    {
        static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *IS.get_or_init(|| only_built_in(&on_the_bus()))
    }
    #[cfg(not(target_os = "linux"))]
    let names: Vec<String> = cards().into_iter().map(|card| card.name).collect();
    #[cfg(not(target_os = "linux"))]
    are_modest(&names)
}

/// The graphics cards as Linux lists them: where each sits, and the number of
/// who made it.
#[cfg(target_os = "linux")]
fn on_the_bus() -> Vec<(String, String)> {
    let all = std::fs::read_dir("/sys/class/drm").into_iter().flatten();
    all.flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card")
                .is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .filter_map(|entry| {
            let device = std::fs::canonicalize(entry.path().join("device")).ok()?;
            let maker = std::fs::read_to_string(device.join("vendor")).ok()?;
            let place = device.file_name()?.to_string_lossy().into_owned();
            Some((place, maker.trim().to_owned()))
        })
        .collect()
}

/// What has a program draw with the stronger card of a computer with two, as
/// many laptops have: by itself it takes the one that shows the desktop, the
/// weaker of them. Empty where nothing has to be said.
#[cfg(target_os = "linux")]
pub fn the_stronger() -> Vec<(&'static str, String)> {
    let all = std::fs::read_dir("/sys/bus/pci/devices")
        .into_iter()
        .flatten();
    let read = |device: &std::path::Path, what: &str| {
        let text = std::fs::read_to_string(device.join(what)).ok()?;
        Some(text.trim().to_owned())
    };
    let cards: Vec<OnTheBus> = all
        .flatten()
        .filter_map(|entry| {
            let device = entry.path();
            // Class 3: what shows or draws pictures.
            read(&device, "class")?.strip_prefix("0x03")?;
            let driver = std::fs::canonicalize(device.join("driver")).ok()?;
            Some(OnTheBus {
                place: entry.file_name().to_string_lossy().into_owned(),
                driver: driver.file_name()?.to_string_lossy().into_owned(),
                shows: read(&device, "boot_vga").as_deref() == Some("1"),
                memory: read(&device, "mem_info_vram_total")
                    .and_then(|bytes| bytes.parse().ok())
                    .unwrap_or(0),
            })
        })
        .collect();
    stronger_of(&cards)
}

#[cfg(target_os = "linux")]
struct OnTheBus {
    place: String,
    driver: String,
    /// Shows the desktop.
    shows: bool,
    /// Its own, as the driver of AMD tells it.
    memory: u64,
}

#[cfg(target_os = "linux")]
fn stronger_of(cards: &[OnTheBus]) -> Vec<(&'static str, String)> {
    let Some(shows) = cards.iter().find(|card| card.shows) else {
        return Vec::new();
    };
    // What sits in the processor: Intel's always at the same place, AMD's
    // with little memory of its own.
    const LITTLE: u64 = 3 << 30;
    let weak = match shows.driver.as_str() {
        "i915" | "xe" => shows.place == "0000:00:02.0",
        "amdgpu" => shows.memory < LITTLE,
        _ => false,
    };
    if !weak {
        return Vec::new();
    }
    let others = || cards.iter().filter(|card| !card.shows);
    if others().any(|card| card.driver == "nvidia") {
        // As NVIDIA's own `prime-run` does.
        return vec![
            ("__NV_PRIME_RENDER_OFFLOAD", "1".to_owned()),
            ("__VK_LAYER_NV_optimus", "NVIDIA_only".to_owned()),
            ("__GLX_VENDOR_LIBRARY_NAME", "nvidia".to_owned()),
        ];
    }
    others()
        .filter(|card| match card.driver.as_str() {
            "amdgpu" => card.memory >= LITTLE,
            driver => matches!(driver, "i915" | "xe" | "nouveau"),
        })
        .max_by_key(|card| card.memory)
        .map(|card| {
            let place = card.place.replace([':', '.'], "_");
            ("DRI_PRIME", format!("pci-{place}"))
        })
        .into_iter()
        .collect()
}

/// Intel's chips in its processors always sit at the same place, and its
/// cards never do.
#[cfg(target_os = "linux")]
fn only_built_in(cards: &[(String, String)]) -> bool {
    !cards.is_empty()
        && cards
            .iter()
            .all(|(place, maker)| maker == "0x8086" && place == "0000:00:02.0")
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn are_modest(names: &[String]) -> bool {
    let built_in = |name: &String| {
        let own = ["HD Graphics", "Iris"];
        name.contains("Intel") && own.iter().any(|one| name.contains(one))
    };
    let stronger = |name: &String| {
        let makers = ["NVIDIA", "GeForce", "Radeon", "AMD", "Arc"];
        makers.iter().any(|one| name.contains(one))
    };
    names.iter().any(built_in) && !names.iter().any(stronger)
}

/// `date` as Windows notes it: `5-31-2024`. `today` in days since 1970.
fn card(name: String, driver: String, date: &str, today: i64) -> Card {
    let parts: Vec<i64> = date.split('-').filter_map(|one| one.parse().ok()).collect();
    let date = match parts[..] {
        [month @ 1..=12, day @ 1..=31, year @ 1990..=2100] => Some((year, month, day)),
        _ => None,
    };
    let basic = name.starts_with("Microsoft Basic") || name.contains("VGA");
    let age = |(year, month, _): (i64, i64, i64)| {
        // Close enough to count years by.
        today - ((year - 1970) * 1461 / 4 + (month - 1) * 61 / 2)
    };
    let advice = if basic {
        Some(Advice::Missing)
    } else {
        date.filter(|date| age(*date) > OLD * 365)
            .map(|_| Advice::Old)
    };
    Card {
        name,
        driver,
        date: date.map(|(year, month, day)| format!("{year}-{month:02}-{day:02}")),
        advice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_game_draws_with_the_card_beside_the_one_in_the_processor() {
        let card = |place: &str, driver: &str, shows, gigabytes: u64| OnTheBus {
            place: place.to_owned(),
            driver: driver.to_owned(),
            shows,
            memory: gigabytes << 30,
        };
        let intel = || card("0000:00:02.0", "i915", true, 0);
        assert!(stronger_of(&[]).is_empty());
        assert!(stronger_of(&[intel()]).is_empty());
        let nvidia = stronger_of(&[intel(), card("0000:01:00.0", "nvidia", false, 0)]);
        assert_eq!(nvidia[0].0, "__NV_PRIME_RENDER_OFFLOAD");
        let amd = |shows, own: u64| {
            [
                card("0000:03:00.0", "amdgpu", shows, 12),
                card("0000:10:00.0", "amdgpu", !shows, own),
            ]
        };
        // The desktop is on the strong one already.
        assert!(stronger_of(&amd(true, 0)).is_empty());
        let named = [("DRI_PRIME", "pci-0000_03_00_0".to_owned())];
        assert_eq!(stronger_of(&amd(false, 0)), named);
        // Two strong ones: the user's own affair.
        assert!(stronger_of(&amd(false, 8)).is_empty());
        // Another passes a card through to a guest system.
        assert!(stronger_of(&[intel(), card("0000:01:00.0", "vfio-pci", false, 0)]).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn intel_beside_another_card_is_not_modest() {
        let card = |place: &str, maker: &str| (place.to_owned(), maker.to_owned());
        let own = card("0000:00:02.0", "0x8086");
        assert!(only_built_in(std::slice::from_ref(&own)));
        assert!(!only_built_in(&[own, card("0000:01:00.0", "0x10de")]));
        assert!(!only_built_in(&[card("0000:03:00.0", "0x8086")]));
        assert!(!only_built_in(&[]));
    }

    #[test]
    fn what_is_built_into_a_processor_is_modest() {
        let are = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            are_modest(&names)
        };
        assert!(are(&["Intel(R) UHD Graphics 620"]));
        assert!(are(&["Intel(R) Iris(R) Xe Graphics"]));
        assert!(!are(&[
            "Intel(R) UHD Graphics 630",
            "NVIDIA GeForce GTX 1050"
        ]));
        assert!(!are(&["Intel(R) Arc(TM) A750 Graphics"]));
        assert!(!are(&["Microsoft Basic Display Adapter"]));
        assert!(!are(&[]));
    }

    #[test]
    fn an_old_driver_is_told_from_a_new_one() {
        // 2026-12-20
        let today = 20_807;
        let of = |name: &str, date| card(name.into(), "1.2".into(), date, today);
        let new = of("NVIDIA GeForce RTX 3060", "5-31-2025");
        assert_eq!(new.date.as_deref(), Some("2025-05-31"));
        assert_eq!(new.advice, None);
        assert_eq!(of("Radeon HD 7700", "2-9-2022").advice, Some(Advice::Old));
        // The one of Windows itself always carries the same old date.
        let basic = of("Microsoft Basic Display Adapter", "6-21-2006");
        assert_eq!(basic.advice, Some(Advice::Missing));
        assert_eq!(of("A card", "unknown").advice, None);
    }
}
