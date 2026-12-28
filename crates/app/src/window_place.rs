// SPDX-License-Identifier: GPL-3.0-only

//! Remembers where the window was. All measures are logical: the same
//! window has the same numbers on a fine and on a coarse screen.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{Manager, Runtime, WebviewWindow, WindowEvent};

const FILE_NAME: &str = "window.json";
const SMALLEST: (f64, f64) = (900.0, 600.0);
/// How much of the title bar has to be on a screen to get hold of it.
const GRIP: (f64, f64) = (160.0, 24.0);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    #[serde(flatten)]
    pub area: Area,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

/// The stored place if it can be used with these screens. One that was
/// unplugged since then must not hide the window, so its place is dropped;
/// a window larger than its screen becomes smaller and covers it from its edge
/// on, instead of hanging over the other one.
pub fn fit(place: Place, screens: &[Area]) -> Option<Place> {
    let Area {
        x,
        y,
        width,
        height,
    } = place.area;
    if ![x, y, width, height].iter().all(|n| n.is_finite()) {
        return None;
    }
    let screen = screens.iter().find(|screen| {
        let middle = x + width / 2.0;
        middle >= screen.x
            && middle < screen.x + screen.width
            && y >= screen.y
            && y + GRIP.1 <= screen.y + screen.height
            && x + width >= screen.x + GRIP.0
            && x <= screen.x + screen.width - GRIP.0
    })?;
    let x = if width > screen.width { screen.x } else { x };
    let y = if height > screen.height { screen.y } else { y };
    let width = width.min(screen.width).max(SMALLEST.0);
    let height = height.min(screen.height).max(SMALLEST.1);
    Some(Place {
        area: Area {
            x,
            y,
            width,
            height,
        },
        ..place
    })
}

pub fn read(data_dir: &Path) -> Option<Place> {
    serde_json::from_slice(&fs::read(data_dir.join(FILE_NAME)).ok()?).ok()
}

fn write(file: &Path, place: &Place) -> std::io::Result<()> {
    let fresh = file.with_extension("new");
    fs::write(&fresh, serde_json::to_vec(place)?)?;
    deck16_core::patient::rename_briefly(fresh, file)
}

fn screens<R: Runtime>(window: &WebviewWindow<R>) -> Vec<Area> {
    let Ok(monitors) = window.available_monitors() else {
        return Vec::new();
    };
    monitors
        .iter()
        .map(|monitor| {
            let scale = monitor.scale_factor();
            let at = monitor.position().to_logical::<f64>(scale);
            let size = monitor.size().to_logical::<f64>(scale);
            Area {
                x: at.x,
                y: at.y,
                width: size.width,
                height: size.height,
            }
        })
        .collect()
}

fn current<R: Runtime>(window: &WebviewWindow<R>, before: Option<Place>) -> Option<Place> {
    if window.is_minimized().ok()? {
        return before;
    }
    let fullscreen = crate::window_mode::is_fullscreen(window);
    if fullscreen {
        // Keep the size to go back to.
        return before.map(|place| Place {
            fullscreen,
            ..place
        });
    }
    let maximized = window.is_maximized().ok()?;
    if maximized {
        return before.map(|place| Place {
            maximized,
            fullscreen,
            ..place
        });
    }
    let scale = window.scale_factor().ok()?;
    let at = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Place {
        area: Area {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
        },
        maximized,
        fullscreen,
    })
}

/// The latest known place and where it is kept.
pub struct Keeper {
    file: PathBuf,
    place: Mutex<Option<Place>>,
}

impl Keeper {
    /// Writes the place down. Failing is fine: the window then opens in the
    /// middle.
    pub fn save(&self) {
        let place = self.place.lock().map(|place| *place).unwrap_or_default();
        if let Some(place) = place {
            let _ = write(&self.file, &place);
        }
    }
}

/// The window, whose `inside` has `frame` around it, moved and made smaller
/// until all of it can be seen in the `free` part of the screen.
#[cfg(any(windows, test))]
fn within(free: Area, inside: Area, frame: (f64, f64)) -> Area {
    let width = inside.width.min(free.width - frame.0).max(SMALLEST.0);
    let height = inside.height.min(free.height - frame.1).max(SMALLEST.1);
    let along = |at: f64, long: f64, from: f64, room: f64| at.min(from + room - long).max(from);
    Area {
        x: along(inside.x, width + frame.0, free.x, free.width),
        y: along(inside.y, height + frame.1, free.y, free.height),
        width,
        height,
    }
}

/// Keeps the window clear of the taskbar, which lies over it otherwise.
#[cfg(windows)]
fn clear_of_the_taskbar<R: Runtime>(window: &WebviewWindow<R>) -> Option<()> {
    let monitor = window.current_monitor().ok()??;
    let free = monitor.work_area();
    let scale = window.scale_factor().ok()?;
    let at = window.outer_position().ok()?.to_logical::<f64>(scale);
    let inner = window.inner_size().ok()?.to_logical::<f64>(scale);
    let outer = window.outer_size().ok()?.to_logical::<f64>(scale);
    let corner = free.position.to_logical::<f64>(scale);
    let room = free.size.to_logical::<f64>(scale);
    let now = Area {
        x: at.x,
        y: at.y,
        width: inner.width,
        height: inner.height,
    };
    let free = Area {
        x: corner.x,
        y: corner.y,
        width: room.width,
        height: room.height,
    };
    let frame = (outer.width - inner.width, outer.height - inner.height);
    let better = within(free, now, frame);
    if better != now {
        let _ = window.set_size(tauri::LogicalSize::new(better.width, better.height));
        let _ = window.set_position(tauri::LogicalPosition::new(better.x, better.y));
    }
    Some(())
}

/// Puts the window where it was last time and follows it from now on.
/// Returns whether it covered the screen.
pub fn restore<R: Runtime>(window: &WebviewWindow<R>, data_dir: &Path) -> bool {
    let place = read(data_dir).and_then(|place| fit(place, &screens(window)));
    if let Some(Place {
        area, maximized, ..
    }) = place
    {
        // The position first: the size then counts for the right screen.
        let _ = window.set_position(tauri::LogicalPosition::new(area.x, area.y));
        let _ = window.set_size(tauri::LogicalSize::new(area.width, area.height));
        if maximized {
            let _ = window.maximize();
        }
    }
    #[cfg(windows)]
    if !place.is_some_and(|place| place.maximized) {
        clear_of_the_taskbar(window);
    }
    window.manage(Keeper {
        file: data_dir.join(FILE_NAME),
        place: Mutex::new(place),
    });
    let followed = window.clone();
    window.on_window_event(move |event| {
        let keeper = followed.state::<Keeper>();
        match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                if let Ok(mut place) = keeper.place.lock() {
                    *place = current(&followed, *place).or(*place);
                }
            }
            WindowEvent::CloseRequested { .. } => keeper.save(),
            _ => {}
        }
    });
    place.is_some_and(|place| place.fullscreen)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }
    const fn place(x: f64, y: f64, width: f64, height: f64) -> Place {
        Place {
            area: area(x, y, width, height),
            maximized: false,
            fullscreen: false,
        }
    }
    const BOOK: Area = area(0.0, 0.0, 1728.0, 1117.0);
    const DESK: Area = area(1728.0, 0.0, 1920.0, 1080.0);

    #[test]
    fn a_window_comes_back_where_it_was() {
        for at in [
            place(200.0, 100.0, 1280.0, 800.0),
            place(2000.0, 60.0, 1280.0, 800.0),
        ] {
            assert_eq!(fit(at, &[BOOK, DESK]), Some(at));
        }
    }

    #[test]
    fn a_window_is_never_lost_with_its_screen() {
        assert_eq!(fit(place(2000.0, 60.0, 1280.0, 800.0), &[BOOK]), None);
        assert_eq!(fit(place(200.0, -300.0, 1280.0, 800.0), &[BOOK]), None);
        assert_eq!(fit(place(200.0, 1110.0, 1280.0, 800.0), &[BOOK]), None);
        assert_eq!(fit(place(f64::NAN, 0.0, 1280.0, 800.0), &[BOOK]), None);
        assert_eq!(fit(place(0.0, 0.0, 1280.0, 800.0), &[]), None);
    }

    #[test]
    fn a_window_fits_its_screen() {
        let large = fit(
            place(0.0, 0.0, 5000.0, 3000.0),
            &[area(0.0, 0.0, 5100.0, 1000.0)],
        );
        assert_eq!(large, Some(place(0.0, 0.0, 5000.0, 1000.0)));
        // As large as the desk's screen, but opened on the book.
        let over = fit(place(60.0, 30.0, 1920.0, 900.0), &[BOOK, DESK]);
        assert_eq!(over, Some(place(0.0, 30.0, 1728.0, 900.0)));
        let small = fit(place(100.0, 100.0, 300.0, 200.0), &[BOOK]).unwrap();
        assert_eq!((small.area.width, small.area.height), SMALLEST);
    }

    #[test]
    fn a_window_stays_clear_of_the_taskbar() {
        // A laptop of 1920 x 1080 at 125 %, and the bar at its foot.
        let free = area(0.0, 0.0, 1536.0, 816.0);
        let frame = (16.0, 39.0);
        let middle = area(120.0, 12.0, 1280.0, 800.0);
        assert_eq!(within(free, middle, frame), area(120.0, 0.0, 1280.0, 777.0));
        let fits = area(50.0, 40.0, 1000.0, 700.0);
        assert_eq!(within(free, fits, frame), fits);
        // Above the bar, but reaching below it: moved up.
        let low = area(50.0, 300.0, 1000.0, 700.0);
        assert_eq!(within(free, low, frame).y, 77.0);
    }

    #[test]
    fn a_place_survives_the_disk_and_damage_is_no_problem() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        let file = dir.path().join(FILE_NAME);
        let at = place(20.5, 60.0, 1280.0, 800.0);
        write(&file, &at).unwrap();
        assert_eq!(read(dir.path()), Some(at));
        fs::write(&file, b"{\"x\":1").unwrap();
        assert_eq!(read(dir.path()), None);
    }
}
