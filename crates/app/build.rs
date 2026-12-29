// SPDX-License-Identifier: GPL-3.0-only

//! Declares the app's commands, so that each one needs an explicit
//! permission in `capabilities/main.json`, and runs the usual Tauri steps.

use std::path::Path;

const COMMANDS: &[&str] = &[
    "start",
    "set_setting",
    "diagnostics_report",
    "save_report",
    "graphics_cards",
    "third_party_licenses",
    "open_link",
    "report_problem",
    "server_list",
    "stored_servers",
    "ping_servers",
    "visit_server",
    "quick_server",
    "saved_servers",
    "set_favourite",
    "enter_server",
    "forget_server",
    "installed_games",
    "install_plan",
    "choose_disc",
    "choose_own",
    "removal_plan",
    "remove_game",
    "remove_hd_textures",
    "find_pack",
    "components",
    "choose_version",
    "take_former_saves",
    "look_dropped",
    "bring_dropped",
    "cancel_dropped",
    "inserted_disc",
    "read_disc",
    "finish_discs",
    "drop_discs",
    "consoles",
    "choose_console",
    "choose_console_way",
    "choose_tried",
    "choose_former",
    "remove_tried",
    "choose_console_picture",
    "show_game",
    "free_space",
    "soundtrack",
    "start_theme",
    "storage",
    "clear_storage",
    "mods_search",
    "mods_news",
    "mod_details",
    "mods_bringing",
    "server_needs",
    "server_files",
    "server_files_fetch",
    "mods_library",
    "mods_refresh",
    "mod_fetch",
    "cancel_mod",
    "mod_switch",
    "mod_lacks",
    "mod_remove",
    "mod_readme",
    "mods_set",
    "open_mod_page",
    "styles",
    "set_style",
    "set_tuning",
    "set_profile",
    "install",
    "cancel_install",
    "make_ready",
    "setup_open",
    "show_setup",
    "set_key",
    "takes_key",
    "play",
    "wait_for_game",
    "return_to_game",
    "end_game",
    "follow_window",
    "set_fullscreen",
    "window_ready",
    "drag_window",
    "window_action",
    "warm_pictures",
    "expert_files",
    "fine",
    "set_fine",
    "demos",
    "quick_start",
    "show_demo",
    "demo_key",
    "demo_lacks",
    "demo_fetch",
    "rename_demo",
    "trash_demo",
    "measured",
    "expert_usual",
    "expert_read",
    "expert_save",
    "expert_restore",
    "expert_open",
    "mods_everywhere",
    "controls",
    "set_controls",
    "pads",
    "pad_press",
];

/// Where the finished interface is expected (`build.frontendDist`).
const INTERFACE: &str = "../../ui/dist";

fn main() {
    // Tauri wants the interface at compile time. A fresh checkout does not
    // have it yet; with this stand-in, checks and tests work all the same.
    let page = Path::new(INTERFACE).join("index.html");
    if !page.exists() {
        std::fs::create_dir_all(INTERFACE).expect("cannot create ui/dist");
        std::fs::write(
            &page,
            "<!doctype html><title>Run npm run build in ui/ first</title>",
        )
        .expect("cannot write the stand-in page");
    }
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    tauri_build::try_build(attributes).expect("the Tauri build step failed");
}
