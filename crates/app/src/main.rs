// SPDX-License-Identifier: GPL-3.0-only

// Without this, Windows opens a console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    deck16_app::run();
}
