// SPDX-License-Identifier: GPL-3.0-only

//! The Deck16 app window.
//!
//! This crate connects two things that know nothing about each other: the
//! core (all rules, no display) and the interface in `ui/` (all display, no
//! rules). It adds a window, a handful of commands and a source for
//! pictures. The commands are the contract with the interface; existing ones
//! keep their name and shape, new features add new ones.
//!
//! The window is locked down: it shows only the pages built into the app,
//! may call only the commands below (`capabilities/main.json`) and opens
//! other websites only in the user's browser and only from a fixed list.

#[cfg(target_os = "macos")]
mod fence;
mod frame_rate;
mod game_window;
mod graphics;
#[cfg(target_os = "macos")]
mod mouse_stick;
mod pad;
mod pick;
#[cfg(target_os = "linux")]
mod power;
mod session;
mod shell;
#[cfg(target_os = "macos")]
mod sound;
mod trash;
mod window_mode;
mod window_place;

pub use session::GameEnd;
pub use shell::{links, BroughtView, How, SetWork, Shell, Start, StylesView, ERROR_CODES};

use deck16_core::api::ErrorInfo;
use deck16_core::art::{Art, ART_DIR_NAME};
use deck16_core::catalog::{bundled_catalog, test_key_trusted};
use deck16_core::diagnostics::Diagnostics;
use deck16_core::dropped::Find;
use deck16_core::emulator::picture::Picture;
use deck16_core::emulator::TitleState;
use deck16_core::fine::Fine;
use deck16_core::install::{Plan, Progress};
use deck16_core::log::{Level, Log};
use deck16_core::mods;
use deck16_core::paths::data_dir;
use deck16_core::play::Installed;
use deck16_core::quick::Beginning;
use deck16_core::screen::{Display, Screens};
use deck16_core::servers::{ahead, Answer, Entered, SavedServers, ServerList, Visit};
use deck16_core::settings::Settings;
use deck16_core::style::{Profile, Style, Tuning};
use deck16_core::vault::VaultError;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::http::{Response, StatusCode};
use tauri::ipc::Channel;
use tauri::utils::config::Color;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use window_mode::{Mode, News};

/// The address scheme of the pictures: `deck16-art://localhost/box/x.jpg`.
const ART_SCHEME: &str = "deck16-art";
/// Below this the pictures of The Vault, `deck16-art://localhost/vault/x`.
const VAULT_PREFIX: &str = "vault/";
const MODDB_PICTURES: &str = "vault/mods/m/";
/// The music of the user's own games, `deck16-art://localhost/music/ut99/3`.
const MUSIC_PREFIX: &str = "music/";
const WINDOW: &str = "main";

/// Every piece of foreign software in the app, with its license text.
const THIRD_PARTY_LICENSES: &str = include_str!("../../../licenses/THIRD-PARTY-APP.txt");

// ------------------------------------------------------------------ commands

/// Whether the start screen's title can be played; fetches it once first
/// if the game is not here.
#[tauri::command(async)]
fn start_theme(shell: State<'_, Shell>) -> bool {
    shell.start_theme()
}

#[tauri::command(async)]
fn start(shell: State<'_, Shell>) -> Result<Start, ErrorInfo> {
    shell.start()
}

#[tauri::command(async)]
fn set_setting(
    shell: State<'_, Shell>,
    key: String,
    value: Option<String>,
) -> Result<Settings, ErrorInfo> {
    shell.set_setting(&key, value.as_deref())
}

#[tauri::command(async)]
fn diagnostics_report(shell: State<'_, Shell>) -> Diagnostics {
    shell.diagnostics()
}

/// Writes the report into a file and shows it: nothing is sent anywhere.
#[tauri::command(async)]
fn save_report(shell: State<'_, Shell>) -> Result<(), ErrorInfo> {
    shell.save_report(show_in_folder)
}

#[tauri::command(async)]
fn graphics_cards() -> Vec<deck16_core::card::Card> {
    deck16_core::card::cards()
}

#[tauri::command(async)]
fn third_party_licenses() -> &'static str {
    THIRD_PARTY_LICENSES
}

#[tauri::command(async)]
fn open_link(shell: State<'_, Shell>, name: String) -> Result<(), ErrorInfo> {
    shell.open_link(&name, |address| open::that_detached(address))
}

/// The bytes that are free on the disk where Deck16 keeps its things, if
/// the system says.
/// The music of a game, with what of it can be played here.
#[tauri::command(async)]
fn soundtrack(shell: State<'_, Shell>, game: String) -> Option<deck16_core::music::Soundtrack> {
    shell.soundtrack(&game)
}

#[tauri::command(async)]
fn free_space(shell: State<'_, Shell>) -> Option<u64> {
    shell.free_space()
}

/// How much room Deck16's own folder takes, and how much of it can go.
#[tauri::command(async)]
fn storage(shell: State<'_, Shell>) -> deck16_core::tidy::Storage {
    shell.storage()
}

/// Removes what was fetched and is not in use. Answers like `storage`.
#[tauri::command(async)]
fn clear_storage(shell: State<'_, Shell>) -> Result<deck16_core::tidy::Storage, ErrorInfo> {
    shell.clear_storage()
}

/// Shows a file or folder in the file manager of the system, marked where
/// the system can do that.
fn show_in_folder(place: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let mut finder = std::process::Command::new("/usr/bin/open");
        finder.arg("-R").arg(place);
        finder.spawn().map(|_| ())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own way of quoting, and only that.
        let mut explorer = std::process::Command::new("explorer.exe");
        explorer.raw_arg(format!("/select,\"{}\"", place.display()));
        explorer.spawn().map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        // What all common file managers answer to. It takes some a moment
        // to start, and one that never does leaves the plain way.
        let told = std::process::Command::new("dbus-send")
            .args(["--session", "--print-reply", "--reply-timeout=5000"])
            .args(["--dest=org.freedesktop.FileManager1"])
            .arg("/org/freedesktop/FileManager1")
            .arg("org.freedesktop.FileManager1.ShowItems")
            .arg(format!("array:string:{}", address_of(place)))
            .arg("string:")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if told.is_ok_and(|status| status.success()) {
            return Ok(());
        }
        open::that_detached(place.parent().unwrap_or(place))
    }
}

/// A file as an address, with everything but plain letters written out:
/// `dbus-send` parts its lists by commas.
#[cfg(not(any(target_os = "macos", windows)))]
fn address_of(place: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte);
    let bytes = place.as_os_str().as_bytes().iter();
    bytes.fold("file://".to_owned(), |all, &byte| match plain(byte) {
        true => all + &char::from(byte).to_string(),
        false => all + &format!("%{byte:02X}"),
    })
}

/// Shows the user's own game for a console where it lies.
#[tauri::command(async)]
fn show_game(shell: State<'_, Shell>, game: String) -> Result<(), ErrorInfo> {
    shell.show_game(&game, show_in_folder)
}

#[tauri::command(async)]
fn report_problem(shell: State<'_, Shell>, message: String) {
    shell.report_problem(&message);
}

#[tauri::command(async)]
fn server_list(shell: State<'_, Shell>, game: String) -> Result<ServerList, ErrorInfo> {
    shell.server_list(&game)
}

#[tauri::command(async)]
fn stored_servers(shell: State<'_, Shell>, game: String) -> Result<ServerList, ErrorInfo> {
    shell.stored_servers(&game)
}

#[tauri::command(async)]
fn ping_servers(
    shell: State<'_, Shell>,
    game: String,
    addresses: Vec<String>,
) -> Result<Vec<Answer>, ErrorInfo> {
    shell.ping_servers(&game, &addresses)
}

#[tauri::command(async)]
fn visit_server(
    shell: State<'_, Shell>,
    game: String,
    address: String,
) -> Result<Visit, ErrorInfo> {
    shell.visit_server(&game, &address)
}

#[tauri::command(async)]
fn quick_server(shell: State<'_, Shell>, game: String) -> Result<Visit, ErrorInfo> {
    shell.quick_server(&game)
}

#[tauri::command(async)]
fn saved_servers(shell: State<'_, Shell>, game: String) -> Result<SavedServers, ErrorInfo> {
    shell.saved_servers(&game)
}

#[tauri::command(async)]
fn set_favourite(
    shell: State<'_, Shell>,
    game: String,
    address: String,
    favourite: bool,
) -> Result<SavedServers, ErrorInfo> {
    shell.set_favourite(&game, &address, favourite)
}

/// Takes an address the user typed in.
#[tauri::command(async)]
fn enter_server(
    shell: State<'_, Shell>,
    game: String,
    typed: String,
) -> Result<Entered, ErrorInfo> {
    shell.enter_server(&game, &typed)
}

#[tauri::command(async)]
fn forget_server(
    shell: State<'_, Shell>,
    game: String,
    address: String,
) -> Result<SavedServers, ErrorInfo> {
    shell.forget_server(&game, &address)
}

#[tauri::command(async)]
fn installed_games(shell: State<'_, Shell>) -> Result<Vec<Installed>, ErrorInfo> {
    shell.installed_games()
}

#[tauri::command(async)]
fn install_plan(shell: State<'_, Shell>, game: String) -> Result<Plan, ErrorInfo> {
    shell.install_plan(&game)
}

/// Asks for the image of an original disc. `prompt` is shown above the choice.
#[tauri::command(async)]
fn choose_disc(
    window: WebviewWindow,
    shell: State<'_, Shell>,
    game: String,
    prompt: String,
) -> Result<Option<String>, ErrorInfo> {
    shell.choose_disc(&game, || {
        Ok(pick::discs(&window, &prompt)?.into_iter().next())
    })
}

/// Writes down how long the window for choosing took to be asked for. It
/// once took seconds, and only the log of a user's own Mac shows that.
fn note_wait(shell: &Shell) {
    let (waited, clicks) = pick::last_time();
    let heard = if clicks { "heard" } else { "not heard" };
    let note = format!("asked for after {waited} ms, clicks in it {heard}");
    shell.write(Level::Info, "file-panel", &note);
}

/// Lets the user choose the images of their own discs, or the setup on one,
/// or an archive with the game. They count as dropped then. Answers with
/// false if nothing was chosen.
#[tauri::command(async)]
fn choose_own(
    window: WebviewWindow,
    shell: State<'_, Shell>,
    prompt: String,
) -> Result<bool, ErrorInfo> {
    let files = pick::own(&window, &prompt).map_err(|error| ErrorInfo {
        code: "io-error",
        message: format!("the choice of files failed: {error}"),
        details: Vec::new(),
    })?;
    note_wait(&shell);
    let any = !files.is_empty();
    if any {
        shell.note_dropped(files);
    }
    Ok(any)
}

/// Looks at what was last dropped onto the window: everything found in it
/// and what Deck16 can do with it. Changes nothing.
#[tauri::command(async)]
async fn look_dropped(
    app: tauri::AppHandle,
    in_view: Option<String>,
    on_page: bool,
    progress: Channel<deck16_core::dropped::Looking>,
) -> Vec<Find> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let mut last = None::<(Instant, u32)>;
        app.state::<Shell>()
            .look_dropped(in_view, on_page, &mut |now| {
                // Every new file is told, and one that takes long ten times a
                // second.
                let due = last.is_none_or(|(told, file)| {
                    file != now.file || told.elapsed() >= Duration::from_millis(100)
                });
                if due {
                    let _ = progress.send(now.clone());
                    last = Some((Instant::now(), now.file));
                }
            })
    });
    work.await.unwrap_or_default()
}

/// What removing a game would take away. An error with a code if Deck16 did
/// not install it: such a game is never touched.
#[tauri::command(async)]
fn removal_plan(
    shell: State<'_, Shell>,
    game: String,
) -> Result<deck16_core::remove::Plan, ErrorInfo> {
    shell.removal_plan(&game)
}

/// Takes a game off this machine. With `keep_settings` its settings, saved
/// games and whatever came after the installation stay. Answers with the
/// bytes that became free.
#[tauri::command(async)]
fn remove_game(
    shell: State<'_, Shell>,
    game: String,
    keep_settings: bool,
) -> Result<u64, ErrorInfo> {
    shell.remove_game(&game, keep_settings)
}

/// Takes the better textures of a game away again that Deck16 has laid.
#[tauri::command(async)]
fn remove_hd_textures(shell: State<'_, Shell>, game: String) -> Result<u64, ErrorInfo> {
    shell.remove_hd_textures(&game)
}

/// Whether a pack of better textures is in the folder for downloads yet.
#[tauri::command(async)]
fn find_pack(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    game: String,
    link: String,
) -> &'static str {
    let downloads = app.path().download_dir();
    downloads.map_or("nothing", |folder| shell.find_pack(&game, &link, &folder))
}

/// The emulators and Wines on this machine: which version runs, and whether
/// the one before it is still there to go back to.
#[tauri::command(async)]
fn components(shell: State<'_, Shell>) -> Vec<deck16_core::versions::State> {
    shell.components()
}

/// Goes back to the version before the newest one of such a program, or to
/// the newest one again. Answers like `components`.
#[tauri::command(async)]
fn choose_version(
    shell: State<'_, Shell>,
    id: String,
    back: bool,
) -> Result<Vec<deck16_core::versions::State>, ErrorInfo> {
    shell.choose_version(&id, back)
}

/// Takes the saves of a console game from before its last start, or those of
/// now again.
#[tauri::command(async)]
fn take_former_saves(shell: State<'_, Shell>, game: String) -> Result<(), ErrorInfo> {
    shell.take_former_saves(&game)
}

/// Puts the chosen finds where they belong; `progress` hears how far that is.
#[tauri::command]
async fn bring_dropped(
    app: tauri::AppHandle,
    chosen: Vec<u32>,
    games: Vec<(u32, String)>,
    copy: bool,
    progress: Channel<Progress>,
) -> Result<BroughtView, ErrorInfo> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let mut last = None::<Instant>;
        app.state::<Shell>()
            .bring_dropped(&chosen, games, copy, &mut |now| {
                if last.is_none_or(|told| told.elapsed() >= Duration::from_millis(100)) {
                    let _ = progress.send(now);
                    last = Some(Instant::now());
                }
            })
    });
    work.await.unwrap_or_else(|error| {
        Err(ErrorInfo {
            code: "io-error",
            message: format!("the work ended unexpectedly: {error}"),
            details: Vec::new(),
        })
    })
}

/// Ends the look at dropped files, or the work with them.
#[tauri::command(async)]
fn cancel_dropped(shell: State<'_, Shell>) {
    shell.cancel_dropped();
}

/// The disc in the drive, if it has a game that can be brought here.
#[tauri::command(async)]
fn inserted_disc(shell: State<'_, Shell>) -> Option<shell::InsertedView> {
    shell.inserted_disc()
}

/// Reads the disc of a game; `progress` hears how far that is. Answers with
/// what comes next.
#[tauri::command]
async fn read_disc(
    app: tauri::AppHandle,
    game: String,
    progress: Channel<Progress>,
) -> Result<shell::ReadView, ErrorInfo> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let mut last = None::<Instant>;
        app.state::<Shell>().read_disc(&game, &mut |now| {
            if last.is_none_or(|told| told.elapsed() >= Duration::from_millis(100)) {
                let _ = progress.send(now);
                last = Some(Instant::now());
            }
        })
    });
    work.await.unwrap_or_else(|error| {
        Err(ErrorInfo {
            code: "io-error",
            message: format!("the work ended unexpectedly: {error}"),
            details: Vec::new(),
        })
    })
}

/// The user says that there is no further disc.
#[tauri::command(async)]
fn finish_discs(shell: State<'_, Shell>, game: String) -> BroughtView {
    shell.finish_discs(&game)
}

/// Stops the reading of discs and takes away what was read.
#[tauri::command(async)]
fn drop_discs(shell: State<'_, Shell>, game: String) {
    shell.drop_discs(&game);
}

/// The titles for consoles that can be played here, and what they need.
#[tauri::command(async)]
fn consoles(shell: State<'_, Shell>) -> Vec<TitleState> {
    shell.consoles()
}

/// Plays a title that has a port with the port, or with its emulator.
#[tauri::command(async)]
fn choose_console_way(shell: State<'_, Shell>, title: String, port: bool) -> Result<(), ErrorInfo> {
    shell.choose_console_way(&title, port)
}

/// Plays a title with the release of its port that the user brought, or with
/// the one Deck16 knows.
#[tauri::command(async)]
fn choose_tried(shell: State<'_, Shell>, title: String, tried: bool) -> Result<(), ErrorInfo> {
    shell.choose_tried(&title, tried)
}

#[tauri::command(async)]
fn choose_former(shell: State<'_, Shell>, title: String, former: bool) -> Result<(), ErrorInfo> {
    shell.choose_former(&title, former)
}

#[tauri::command(async)]
fn remove_tried(shell: State<'_, Shell>, title: String) -> Result<(), ErrorInfo> {
    shell.remove_tried(&title)
}

#[tauri::command(async)]
fn choose_console_picture(
    shell: State<'_, Shell>,
    title: String,
    picture: Picture,
) -> Result<(), ErrorInfo> {
    shell.choose_console_picture(&title, picture)
}

/// Lets the user choose a game or system files for a console. They count as
/// dropped then; false if nothing was chosen.
#[tauri::command(async)]
fn choose_console(
    window: WebviewWindow,
    shell: State<'_, Shell>,
    prompt: String,
) -> Result<bool, ErrorInfo> {
    let files = pick::any(&window, &prompt).map_err(|error| ErrorInfo {
        code: "io-error",
        message: format!("the choice of files failed: {error}"),
        details: Vec::new(),
    })?;
    note_wait(&shell);
    let any = !files.is_empty();
    if any {
        shell.note_dropped(files);
    }
    Ok(any)
}

/// Answers when the game can be started; `progress` hears only of it if there
/// is something to do before that.
#[tauri::command]
async fn make_ready(
    app: tauri::AppHandle,
    game: String,
    progress: Channel<Progress>,
) -> Result<(), ErrorInfo> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let mut last = None::<Instant>;
        app.state::<Shell>().make_ready(&game, &mut |now| {
            if last.is_none_or(|told| told.elapsed() >= Duration::from_millis(100)) {
                let _ = progress.send(now);
                last = Some(Instant::now());
            }
        })
    });
    work.await.unwrap_or_else(|error| {
        Err(ErrorInfo {
            code: "io-error",
            message: format!("the work ended unexpectedly: {error}"),
            details: Vec::new(),
        })
    })
}

/// Answers when the game is installed; `progress` hears about the way there.
#[tauri::command]
async fn install(
    app: tauri::AppHandle,
    game: String,
    progress: Channel<Progress>,
) -> Result<Option<Installed>, ErrorInfo> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let mut last = None::<(Instant, Progress)>;
        let done = app.state::<Shell>().install(&game, &mut |now| {
            // A download reports far more often than anyone can look.
            let soon = last.as_ref().is_some_and(|(told, before)| {
                before.step == now.step
                    && now.done != now.total
                    && told.elapsed() < Duration::from_millis(100)
            });
            if !soon {
                let _ = progress.send(now.clone());
                last = Some((Instant::now(), now));
            }
        });
        #[cfg(target_os = "macos")]
        if matches!(done, Ok(None)) {
            show_setup_when_open(app, game);
        }
        done
    });
    work.await.unwrap_or_else(|error| {
        Err(ErrorInfo {
            code: "io-error",
            message: format!("the installation ended unexpectedly: {error}"),
            details: Vec::new(),
        })
    })
}

#[tauri::command(async)]
fn mods_search(shell: State<'_, Shell>, wish: mods::Wish) -> Result<mods::Found, ErrorInfo> {
    shell.mods_search(&wish)
}

#[tauri::command(async)]
fn mods_news(shell: State<'_, Shell>, game: String) -> Result<Vec<mods::Entry>, ErrorInfo> {
    shell.mods_news(&game)
}

/// The mods that bring packages another one lacks.
#[tauri::command(async)]
fn mods_bringing(game: String, packages: Vec<String>) -> Vec<mods::index::Bringer> {
    mods::bringing(&game, &packages)
}

/// What a server plays with, and what of it the game has.
#[tauri::command(async)]
fn server_needs(
    shell: State<'_, Shell>,
    game: String,
    map: String,
    mutators: Vec<String>,
) -> Result<Vec<mods::ForServer>, ErrorInfo> {
    shell.server_needs(&game, &map, &mutators)
}

/// What the game lacks of the files a server names itself.
#[tauri::command(async)]
fn server_files(
    shell: State<'_, Shell>,
    game: String,
    address: String,
    map: String,
) -> Result<Option<ahead::Ahead>, ErrorInfo> {
    shell.server_files(&game, &address, &map)
}

#[tauri::command(async)]
fn server_files_fetch(
    shell: State<'_, Shell>,
    game: String,
    address: String,
    map: String,
    progress: Channel<ahead::Progress>,
) -> Result<usize, ErrorInfo> {
    shell.server_files_fetch(&game, &address, &map, &mut |now| {
        let _ = progress.send(now);
    })
}

#[tauri::command(async)]
fn mod_details(
    shell: State<'_, Shell>,
    game: String,
    page: String,
) -> Result<mods::Details, ErrorInfo> {
    shell.mod_details(&game, &page)
}

#[tauri::command(async)]
fn mods_library(shell: State<'_, Shell>) -> Result<mods::View, ErrorInfo> {
    shell.mods_library()
}

#[tauri::command(async)]
fn mods_refresh(shell: State<'_, Shell>) -> Option<String> {
    shell.mods_refresh()
}

#[tauri::command(async)]
fn mod_fetch(
    shell: State<'_, Shell>,
    game: String,
    order: mods::Order,
    progress: Channel<mods::Progress>,
) -> Result<mods::Outcome, ErrorInfo> {
    let mut last = None::<(Instant, mods::Step)>;
    shell.mod_fetch(&game, &order, &mut |now| {
        let soon = last.is_some_and(|(told, step)| {
            step == now.step && told.elapsed() < Duration::from_millis(100)
        });
        if !soon {
            last = Some((Instant::now(), now.step));
            let _ = progress.send(now);
        }
    })
}

#[tauri::command(async)]
fn cancel_mod(shell: State<'_, Shell>, page: String) {
    shell.cancel_mod(&page);
}

#[tauri::command(async)]
fn mod_switch(
    shell: State<'_, Shell>,
    game: String,
    id: String,
    on: bool,
    replace: bool,
) -> Result<mods::Outcome, ErrorInfo> {
    shell.mod_switch(&game, &id, on, replace)
}

/// The packages a start of the game on a map, as one of its mods or in its
/// menu would look for in vain.
#[tauri::command(async)]
fn mod_lacks(
    shell: State<'_, Shell>,
    game: String,
    id: Option<String>,
    map: Option<Beginning>,
) -> Result<Vec<String>, ErrorInfo> {
    shell.mod_lacks(&game, id.as_deref(), map.as_ref())
}

#[tauri::command(async)]
fn mod_remove(shell: State<'_, Shell>, game: String, id: String) -> Result<(), ErrorInfo> {
    shell.mod_remove(&game, &id)
}

#[tauri::command(async)]
fn mod_readme(shell: State<'_, Shell>, id: String) -> Option<String> {
    shell.mod_readme(&id)
}

#[tauri::command(async)]
fn mods_set(
    shell: State<'_, Shell>,
    game: String,
    name: Option<String>,
    what: SetWork,
) -> Result<(), ErrorInfo> {
    shell.mods_set(&game, name.as_deref(), what)
}

/// Opens the page of a mod at the Unreal Archive in the browser.
#[tauri::command(async)]
fn open_mod_page(shell: State<'_, Shell>, page: String) -> Result<(), ErrorInfo> {
    shell.open_mod_page(&page, |address| open::that_detached(address))
}

#[tauri::command(async)]
fn styles(shell: State<'_, Shell>) -> Result<StylesView, ErrorInfo> {
    shell.styles()
}

#[tauri::command(async)]
fn set_style(shell: State<'_, Shell>, game: String, style: Style) -> Result<(), ErrorInfo> {
    shell.set_style(game, style)
}

#[tauri::command(async)]
fn set_tuning(shell: State<'_, Shell>, game: String, tuning: Tuning) -> Result<(), ErrorInfo> {
    shell.set_tuning(game, tuning)
}

/// What a match with bots can be started with.
#[tauri::command(async)]
fn quick_start(
    shell: State<'_, Shell>,
    game: String,
) -> Result<Option<deck16_core::quick::QuickStart>, ErrorInfo> {
    shell.quick_start(&game)
}

/// The matches recorded in a game.
#[tauri::command(async)]
fn demos(
    shell: State<'_, Shell>,
    game: String,
) -> Result<Option<Vec<deck16_core::demos::Demo>>, ErrorInfo> {
    shell.demos(&game)
}

/// What was measured of a game.
#[tauri::command(async)]
fn measured(
    shell: State<'_, Shell>,
    game: String,
) -> Result<Option<Vec<deck16_core::measure::Measured>>, ErrorInfo> {
    shell.measured(&game)
}

/// Shows a recorded match in the file manager.
#[tauri::command(async)]
fn show_demo(shell: State<'_, Shell>, game: String, name: String) -> Result<(), ErrorInfo> {
    let demos = shell.demos(&game)?.unwrap_or_default();
    let found = demos.into_iter().find(|demo| demo.name == name);
    let shown = found.map(|demo| show_in_folder(&demo.path));
    match shown {
        Some(Ok(())) => Ok(()),
        _ => Err(ErrorInfo {
            code: "io-error",
            message: "the recording cannot be shown".to_owned(),
            details: Vec::new(),
        }),
    }
}

/// The key a game records a match with, where a key is the way to it.
#[tauri::command(async)]
fn demo_key(shell: State<'_, Shell>, game: String) -> Result<Option<String>, ErrorInfo> {
    shell.demo_key(&game)
}

/// The files a recorded match was made with that the game does not have.
#[tauri::command(async)]
fn demo_lacks(
    shell: State<'_, Shell>,
    game: String,
    name: String,
) -> Result<Option<Vec<String>>, ErrorInfo> {
    shell.demo_lacks(&game, &name)
}

/// Looks for the files a recorded match lacks, fetches those that are
/// found, and answers with what it lacks after that.
#[tauri::command(async)]
fn demo_fetch(
    shell: State<'_, Shell>,
    game: String,
    name: String,
    key: String,
    progress: Channel<ahead::Progress>,
) -> Result<deck16_core::demos::Lacking, ErrorInfo> {
    shell.demo_fetch(&game, &name, &key, &mut |now| {
        let _ = progress.send(now);
    })
}

/// Gives a recorded match another name.
#[tauri::command(async)]
fn rename_demo(
    shell: State<'_, Shell>,
    game: String,
    name: String,
    to: String,
) -> Result<String, ErrorInfo> {
    shell.rename_demo(&game, &name, &to)
}

/// Lays a recorded match into the wastebasket of the system.
#[tauri::command(async)]
fn trash_demo(shell: State<'_, Shell>, game: String, name: String) -> Result<(), ErrorInfo> {
    shell.trash_demo(&game, &name, trash::put)
}

/// The fine choices and, for each game, what can be chosen.
#[tauri::command(async)]
fn fine(shell: State<'_, Shell>, window: WebviewWindow, game: Option<String>) -> shell::FineView {
    shell.fine(game.as_deref(), screens_of(&window))
}

#[tauri::command(async)]
fn set_fine(shell: State<'_, Shell>, fine: Fine) -> Result<Fine, ErrorInfo> {
    shell.set_fine(fine)
}

#[tauri::command(async)]
fn set_profile(shell: State<'_, Shell>, profile: Profile) -> Result<(), ErrorInfo> {
    shell.set_profile(profile)
}

#[tauri::command(async)]
fn cancel_install(shell: State<'_, Shell>, game: String) {
    shell.cancel_install(&game);
}

/// Whether the setup of a game is still at work.
#[tauri::command(async)]
fn setup_open(game: String) -> bool {
    deck16_core::disc::setup_is_open(&game)
}

/// Brings the window of a setup that waits for the user to the front.
#[tauri::command]
fn show_setup(game: String) -> bool {
    deck16_core::disc::setup_process(&game).is_some_and(game_window::bring_forward)
}

/// Does the same by itself as soon as there is a window, for a setup that
/// was just started. macOS lets none come forward on its own.
#[cfg(target_os = "macos")]
fn show_setup_when_open(app: AppHandle, game: String) {
    std::thread::spawn(move || {
        for _ in 0..120 {
            std::thread::sleep(Duration::from_millis(500));
            let Some(process) = deck16_core::disc::setup_process(&game) else {
                return;
            };
            match game_window::place_of(process) {
                game_window::Place::NotYet => {}
                game_window::Place::InFront => return,
                game_window::Place::Behind => {
                    let _ = app.run_on_main_thread(move || {
                        game_window::bring_forward(process);
                    });
                    return;
                }
            }
        }
    });
}

/// Writes down the key of a game. False: it cannot be one.
#[tauri::command(async)]
fn set_key(shell: State<'_, Shell>, game: String, key: String) -> Result<bool, ErrorInfo> {
    shell.set_key(&game, &key)
}

/// Whether Deck16 can take the key of a game that is still on its way.
#[tauri::command(async)]
fn takes_key(shell: State<'_, Shell>, game: String) -> bool {
    shell.takes_key(&game)
}

/// A screen in its own pixels, which is how the games count that Deck16
/// has to tell a size.
fn display_of(monitor: &tauri::Monitor, cameras: &[window_mode::Camera]) -> Display {
    let at = monitor.position().to_logical::<f64>(monitor.scale_factor());
    let camera = cameras
        .iter()
        .find(|camera| (camera.left - at.x).abs() < 1.0 && (camera.top - at.y).abs() < 1.0)
        .map_or(0.0, |camera| camera.height * monitor.scale_factor());
    Display {
        size: (monitor.size().width, monitor.size().height),
        origin: Some((monitor.position().x, monitor.position().y)),
        sharp: monitor.scale_factor() >= 1.5,
        camera: camera.round() as u32,
        hertz: hertz_of(monitor),
    }
}

/// The screens as they are for the launcher's window now.
fn screens_of(window: &WebviewWindow) -> Option<Screens> {
    let here = window.current_monitor().ok().flatten()?;
    // Told the size of the screen Deck16 is on, a game that opens on
    // the main screen came up as a stamp there. So both are passed on.
    let main = window.primary_monitor().ok().flatten();
    let all = window.available_monitors().unwrap_or_default();
    let cameras = window_mode::cameras(window);
    Some(Screens {
        main: display_of(main.as_ref().unwrap_or(&here), &cameras),
        here: display_of(&here, &cameras),
        here_index: sdl_index(&here, main.as_ref(), &all),
    })
}

/// How many pictures a second a screen shows.
#[cfg(target_os = "macos")]
fn hertz_of(monitor: &tauri::Monitor) -> Option<u32> {
    use objc2_core_graphics::{
        CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode,
        CGGetActiveDisplayList,
    };
    let mut ids: [CGDirectDisplayID; 16] = [0; 16];
    let mut count = 0;
    // SAFETY: there is room for as many as are asked for.
    unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut count) };
    let here = monitor.position().to_logical::<f64>(monitor.scale_factor());
    ids[..count as usize].iter().find_map(|id| {
        let at = CGDisplayBounds(*id).origin;
        ((at.x - here.x).abs() < 1.0 && (at.y - here.y).abs() < 1.0).then_some(())?;
        let mode = CGDisplayCopyDisplayMode(*id)?;
        let hertz = CGDisplayMode::refresh_rate(Some(&mode)).round();
        (hertz >= 24.0).then_some(hertz as u32)
    })
}

#[cfg(windows)]
fn hertz_of(monitor: &tauri::Monitor) -> Option<u32> {
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    };
    let name: Vec<u16> = monitor.name()?.encode_utf16().chain([0]).collect();
    // SAFETY: all of it may be zero, and it says how large it is.
    let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    // SAFETY: the name ends with a zero and `mode` is there for writing.
    let known = unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) };
    // 0 and 1 mean "whatever the screen does".
    (known != 0 && mode.dmDisplayFrequency >= 24).then_some(mode.dmDisplayFrequency)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn hertz_of(monitor: &tauri::Monitor) -> Option<u32> {
    let at = monitor.position();
    game_window::beat_at(at.x, at.y)
}

/// Where `here` stands among the screens the way SDL on a Mac counts them:
/// the main screen first, then the others in the system's own order.
fn sdl_index(
    here: &tauri::Monitor,
    main: Option<&tauri::Monitor>,
    all: &[tauri::Monitor],
) -> Option<u32> {
    let same = |a: &tauri::Monitor, b: &tauri::Monitor| {
        a.position() == b.position() && a.size() == b.size()
    };
    let main = main?;
    let ordered: Vec<&tauri::Monitor> = std::iter::once(main)
        .chain(all.iter().filter(|monitor| !same(monitor, main)))
        .collect();
    ordered
        .iter()
        .position(|monitor| same(monitor, here))
        .and_then(|index| u32::try_from(index).ok())
}

#[tauri::command(async)]
fn play(
    app: AppHandle,
    shell: State<'_, Shell>,
    game: String,
    server: Option<String>,
    how: How,
) -> Result<Vec<String>, ErrorInfo> {
    let screens = app
        .get_webview_window(WINDOW)
        .and_then(|window| screens_of(&window));
    #[cfg(target_os = "macos")]
    let full = how.screen == Some(deck16_core::screen::Screen::Fullscreen);
    #[cfg(target_os = "linux")]
    let windowed = how.screen == Some(deck16_core::screen::Screen::Window);
    let left_out = shell.play(&game, server.as_deref(), how, screens)?;
    #[cfg(not(target_os = "macos"))]
    listen_for_keys(&app, true);
    if let Some(window) = app.get_webview_window(WINDOW) {
        let session = shell.session();
        #[cfg(target_os = "macos")]
        if let Some(script) = shell.mouse_script(&game) {
            // On the full screen the pointer waits where nobody looks.
            let corner = window.current_monitor().ok().flatten().filter(|_| full);
            let corner = corner.map(|screen| {
                let scale = screen.scale_factor();
                let at = screen.position().to_logical::<f64>(scale);
                let size = screen.size().to_logical::<f64>(scale);
                objc2_core_foundation::CGPoint {
                    x: at.x + size.width / 2.0,
                    y: at.y + size.height - 60.0,
                }
            });
            let (session, app) = (session.clone(), app.clone());
            std::thread::spawn(move || {
                mouse_stick::play(&session, &script, corner, |work| {
                    let _ = app.run_on_main_thread(work);
                });
            });
        }
        #[cfg(target_os = "linux")]
        if windowed {
            // The first minute: some change their size on the way.
            let session = session.clone();
            std::thread::spawn(move || {
                let mut last = (0, 0);
                for _ in 0..120 {
                    let Some(process) = session.process() else {
                        return;
                    };
                    game_window::centre(process, &mut last);
                    std::thread::sleep(Duration::from_millis(500));
                }
            });
        }
        #[cfg(target_os = "linux")]
        {
            let (session, game) = (session.clone(), game.clone());
            std::thread::spawn(move || {
                let _full = power::Full::hold(&game);
                while session.process().is_some() {
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            let (game, deck16) = (session.clone(), window.clone());
            std::thread::spawn(move || bring_when_open(&game, &deck16));
        }
        #[cfg(windows)]
        {
            let session = session.clone();
            std::thread::spawn(move || {
                let mut moved = Vec::new();
                while let Some(process) = session.process() {
                    game_window::straighten(process);
                    if game_window::to_main_screen(process, &mut moved) {
                        let how = "taken over to the main screen";
                        app.state::<Shell>().write(Level::Info, "game-window", how);
                    }
                    game_window::show_message(process);
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
        #[cfg(windows)]
        {
            let session = session.clone();
            std::thread::spawn(move || watch_window(&session));
        }
        // A game with Wine keeps its pointer itself, where nothing waits:
        // from outside it would only be put back once it has been away.
        #[cfg(target_os = "macos")]
        if !deck16_core::wine::keeps_pointer(&game) {
            let (session, game, app) = (session.clone(), game.clone(), app.clone());
            std::thread::spawn(move || {
                fence::watch(&session, &game, move |work| {
                    let _ = app.run_on_main_thread(work);
                });
            });
        }
        // Keys or controller: either way the same question.
        let leave = {
            let (session, window) = (session.clone(), window.clone());
            move || {
                // Time for the usual way, and in Deck16 itself the page
                // answers the keys.
                std::thread::sleep(Duration::from_millis(400));
                if window.is_focused().unwrap_or(false) {
                    return;
                }
                // A game that has the screen for itself stays in front
                // of everything until it is hidden.
                #[cfg(target_os = "macos")]
                if let Some(process) = session.process() {
                    game_window::hide(process);
                }
                #[cfg(not(target_os = "macos"))]
                let _ = &session;
                ask_to_leave(&window);
            }
        };
        #[cfg(target_os = "macos")]
        {
            let ahead = Arc::new(AtomicBool::new(false));
            {
                let (session, ahead, app) = (session.clone(), ahead.clone(), app.clone());
                std::thread::spawn(move || listen_while_ahead(&session, &ahead, &app));
            }
            let (session, leave) = (session.clone(), leave.clone());
            std::thread::spawn(move || {
                game_window::watch_keys(
                    || session.process().is_some(),
                    || ahead.load(Ordering::Relaxed),
                    leave,
                )
            });
        }
        std::thread::spawn(move || {
            pad::watch(
                || session.process().is_some(),
                leave,
                |button| {
                    // Only Deck16's own questions listen, and only while
                    // Deck16 is in front.
                    if window.is_focused().unwrap_or(false) {
                        window.state::<Mode>().send(News::Pad { button });
                    }
                },
            );
        });
    }
    Ok(left_out)
}

/// A game that runs with Wine opens behind Deck16: macOS lets no program
/// push itself in front of the one in use. So Deck16 makes way for it as
/// soon as it has a window, unless the user has gone elsewhere meanwhile.
/// One that starts itself anew for every map gets that every time. Windows
/// does the same to a program that takes long to open its window, as the
/// emulators do.
#[cfg(any(windows, target_os = "macos"))]
fn bring_when_open(session: &crate::session::Session, deck16: &WebviewWindow) {
    let mut until = std::time::Instant::now() + Duration::from_secs(180);
    let mut settled = None;
    // Windows usually lets a game come forward by itself, and one that is
    // just taking the screen for itself must not be disturbed at it.
    let patience = if cfg!(windows) { 10 } else { 0 };
    let mut behind = 0;
    loop {
        let again = session.starts_anew();
        let Some(process) = session.process() else {
            return;
        };
        if !again && std::time::Instant::now() > until {
            return;
        }
        if settled.is_some() {
            std::thread::sleep(Duration::from_secs(1));
            if game_window::number_of(process) == settled {
                continue;
            }
            settled = None;
            until = std::time::Instant::now() + Duration::from_secs(60);
        }
        std::thread::sleep(Duration::from_millis(300));
        match game_window::place_of(process) {
            game_window::Place::NotYet => {}
            game_window::Place::InFront if again => settled = game_window::number_of(process),
            game_window::Place::InFront => return,
            game_window::Place::Behind => {
                // Gone to another program meanwhile: that is left alone.
                if !(deck16.is_focused().unwrap_or(false) || game_window::deck16_in_use()) {
                    if again && std::time::Instant::now() < until {
                        continue;
                    }
                    return;
                }
                behind += 1;
                if behind <= patience {
                    continue;
                }
                behind = 0;
                let _ = deck16.run_on_main_thread(move || {
                    game_window::bring_forward(process);
                });
            }
        }
    }
}

/// Command and Q mean the game only while it is in front. As soon as the user
/// is in another program they belong to that one again.
#[cfg(target_os = "macos")]
fn listen_while_ahead(session: &crate::session::Session, ahead: &AtomicBool, app: &AppHandle) {
    while let Some(process) = session.process() {
        // What the system hands out is given back each time, not at the end.
        let now = objc2::rc::autoreleasepool(|_| {
            matches!(game_window::place_of(process), game_window::Place::InFront)
        });
        if ahead.swap(now, Ordering::Relaxed) != now {
            listen_for_keys(app, now);
            window_mode::cover_menu_bar(app, now);
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    ahead.store(false, Ordering::Relaxed);
    listen_for_keys(app, false);
    window_mode::cover_menu_bar(app, false);
}

/// A game whose window is long gone has ended, only not all of it: that is
/// taken away, or nothing else could be played. It comes to that when a game
/// ends itself, as with Alt and F4, which Windows keeps to itself: Deck16
/// cannot take these keys and ask before.
#[cfg(windows)]
fn watch_window(session: &crate::session::Session) {
    const LOOK_EVERY: Duration = Duration::from_millis(500);
    const GONE: Duration = Duration::from_secs(20);
    // One that works on something may only be slow to open the next window.
    const GONE_AT_WORK: Duration = Duration::from_secs(60);
    let mut seen: Option<(u32, std::time::Instant)> = None;
    let mut worked = Duration::ZERO;
    // Its window that was in front last, and how often the way back to it had
    // been asked for by then.
    let mut ahead: Option<(isize, u32)> = None;
    while let Some(process) = session.process() {
        let place = game_window::place_of(process);
        let ways = WAYS_BACK.load(Ordering::Relaxed);
        match place {
            game_window::Place::InFront => ahead = Some((game_window::in_front(), ways)),
            // One that starts itself again for the next map closes its window
            // for that, and once more when the curtain before it falls. Each
            // time the front goes to whatever is behind, and that is Deck16.
            // Where the window is still open, the user has left it.
            game_window::Place::Behind => match ahead {
                Some((window, then)) if then == ways && !game_window::is_open(window) => {
                    if session.comes_again() && game_window::deck16_in_use() {
                        game_window::bring_forward(process);
                    }
                }
                _ => ahead = None,
            },
            game_window::Place::NotYet => {}
        }
        match (place, seen) {
            (game_window::Place::NotYet, Some((of, last))) if of == process => {
                let away = last.elapsed();
                if away > GONE {
                    let now = deck16_core::worked(process).unwrap_or_default();
                    let is_idle = now.saturating_sub(worked) < away / 20;
                    if is_idle || away > GONE_AT_WORK {
                        session.end(|_| false);
                        seen = None;
                    }
                }
            }
            (game_window::Place::NotYet, _) => {}
            _ => {
                seen = Some((process, std::time::Instant::now()));
                worked = deck16_core::worked(process).unwrap_or_default();
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The keys for leaving a game work only while one is running.
fn listen_for_keys(app: &AppHandle, on: bool) {
    let told = app.clone();
    let _ = app.run_on_main_thread(move || {
        if !game_window::listen(on) {
            told.state::<Shell>().note_missing_keys();
        }
    });
}

/// Comes to the front with the question whether to leave the game.
fn ask_to_leave(window: &WebviewWindow) {
    let session = window.state::<Shell>().session();
    #[cfg(windows)]
    WAYS_BACK.fetch_add(1, Ordering::Relaxed);
    #[cfg(windows)]
    if let Some(process) = session.process() {
        // Pressed once more with the question already there, the game has
        // left its screen, and the first answer is the one that counts.
        if !game_window::deck16_in_use() {
            session.note_covered(game_window::covered_screen(process));
        }
    }
    // An emulated console waits while Deck16 asks.
    session.pause();
    let _ = window.unminimize();
    let _ = window.set_focus();
    // A desktop on Linux may only let the window blink for that.
    #[cfg(not(any(windows, target_os = "macos")))]
    game_window::come_forward();
    window.state::<Mode>().send(News::AskToLeave);
}

/// Counts the ways out of the running game and back: whoever still watches
/// over an earlier one leaves it to the next.
#[cfg(windows)]
static WAYS_BACK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Goes back to the running game.
#[tauri::command]
fn return_to_game(#[allow(unused)] app: AppHandle, shell: State<'_, Shell>) -> bool {
    let session = shell.session();
    session.resume();
    let back = session.process().is_some_and(game_window::bring_forward);
    #[cfg(windows)]
    if let Some(screen) = session.covered() {
        let this = WAYS_BACK.fetch_add(1, Ordering::Relaxed) + 1;
        std::thread::spawn(move || {
            if let Some(process) = session.process() {
                let runs = || {
                    session.process() == Some(process) && WAYS_BACK.load(Ordering::Relaxed) == this
                };
                let how = game_window::cover_again(process, screen, runs);
                app.state::<Shell>().write(Level::Info, "game-back", how);
            }
        });
    }
    back
}

/// Ends the running game.
#[tauri::command(async)]
fn end_game(shell: State<'_, Shell>) {
    shell.session().end(game_window::ask_to_close);
}

// ------------------------------------------------------------------ window

/// From now on `news` hears what the interface has to know unasked.
#[tauri::command(async)]
fn follow_window(window: WebviewWindow, news: Channel<News>) {
    window_mode::follow(&window, news);
}

#[tauri::command(async)]
fn set_fullscreen(window: WebviewWindow, full: bool) {
    window_mode::set_fullscreen(&window, full);
}

/// The window before anybody has seen it. It is made out of sight, and the
/// interface in it first fetches what its first picture needs: shown at
/// once, it would be a dark pane for that long, which looks like a fault.
struct Opening {
    /// It covered the screen last time.
    fullscreen: bool,
    opened: AtomicBool,
}

/// Longer than this nobody waits for a window: should the interface never
/// say that it has drawn itself, the window comes as it is.
const OPENS_AT_LATEST: Duration = Duration::from_secs(3);

/// Shows the window, once. One that covers the screen does so before it is
/// seen, so that it does not come small and jump.
fn open_window(window: &WebviewWindow) {
    let Some(opening) = window.try_state::<Opening>() else {
        return;
    };
    if opening.opened.swap(true, Ordering::SeqCst) {
        return;
    }
    if opening.fullscreen {
        window_mode::set_fullscreen(window, true);
    }
    let _ = window.show();
}

/// The interface has put its first picture together.
#[tauri::command(async)]
fn window_ready(window: WebviewWindow) {
    open_window(&window);
}

/// The interface's own buttons for a window that covers the screen and has
/// no title bar: "minimize" puts Deck16 out of sight, "close" ends it.
#[tauri::command(async)]
fn window_action(app: AppHandle, window: WebviewWindow, action: String) {
    match action.as_str() {
        "minimize" => {
            // A window that covers the screen cannot go to the Dock on a Mac;
            // the app steps aside as a whole, and comes back from the Dock.
            #[cfg(target_os = "macos")]
            let _ = app.hide();
            #[cfg(not(target_os = "macos"))]
            {
                let _ = &app;
                let _ = window.minimize();
            }
        }
        "close" => {
            let _ = window.close();
        }
        _ => {}
    }
}

/// The content reaches to the upper edge, so the interface says where the
/// window can be taken hold of. One that covers the screen becomes a window
/// again under the pointer, as other programs do it.
#[tauri::command(async)]
fn drag_window(window: WebviewWindow) {
    if window_mode::is_fullscreen(&window) {
        window_mode::set_fullscreen(&window, false);
        // The system needs a moment for that, and only then is it known how
        // large the window is.
        std::thread::sleep(Duration::from_millis(120));
        if let (Ok(pointer), Ok(size), Ok(scale)) = (
            window.cursor_position(),
            window.outer_size(),
            window.scale_factor(),
        ) {
            let _ = window.set_position(tauri::PhysicalPosition::new(
                pointer.x - f64::from(size.width) / 2.0,
                pointer.y - 14.0 * scale,
            ));
        }
    }
    let _ = window.start_dragging();
}

/// The settings files of a game, for changing them by hand.
#[tauri::command(async)]
fn expert_files(
    shell: State<'_, Shell>,
    game: String,
) -> Result<Vec<deck16_core::expert::ExpertFile>, ErrorInfo> {
    shell.expert_files(&game)
}

#[tauri::command(async)]
fn expert_read(shell: State<'_, Shell>, game: String, path: PathBuf) -> Result<String, ErrorInfo> {
    shell.expert_read(&game, &path)
}

/// What the file says in a game fresh from its box.
#[tauri::command(async)]
fn expert_usual(
    shell: State<'_, Shell>,
    game: String,
    path: PathBuf,
) -> Result<Option<String>, ErrorInfo> {
    shell.expert_usual(&game, &path)
}

#[tauri::command(async)]
fn expert_save(
    shell: State<'_, Shell>,
    game: String,
    path: PathBuf,
    text: String,
) -> Result<(), ErrorInfo> {
    shell.expert_save(&game, &path, &text)
}

#[tauri::command(async)]
fn expert_restore(shell: State<'_, Shell>, game: String, path: PathBuf) -> Result<(), ErrorInfo> {
    shell.expert_restore(&game, &path)
}

/// Shows a settings file of a game in the file manager, or opens it in the
/// editor of the system.
#[tauri::command(async)]
fn expert_open(
    shell: State<'_, Shell>,
    game: String,
    path: PathBuf,
    edit: bool,
) -> Result<(), ErrorInfo> {
    if !shell.is_expert_file(&game, &path) {
        return Err(ErrorInfo {
            code: "not-allowed",
            message: "this file is not one of the settings of the game".to_owned(),
            details: Vec::new(),
        });
    }
    let opened = if edit {
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("/usr/bin/open")
                .arg("-t")
                .arg(&path)
                .spawn()
                .map(|_| ())
        }
        #[cfg(not(target_os = "macos"))]
        {
            open::that_detached(&path)
        }
    } else {
        show_in_folder(&path)
    };
    opened.map_err(|error| ErrorInfo {
        code: "cannot-open",
        message: error.to_string(),
        details: Vec::new(),
    })
}

/// Whether mods can be searched in all games at once: only with the index.
#[tauri::command(async)]
fn mods_everywhere() -> bool {
    deck16_core::mods::index::here()
}

/// The controller profiles.
#[tauri::command(async)]
fn controls(shell: State<'_, Shell>) -> deck16_core::controls::Controls {
    shell.controls()
}

/// Sets a controller profile: for everything without `game`, else for one
/// game. Without `profile` it goes back to how controllers come.
#[tauri::command(async)]
fn set_controls(
    shell: State<'_, Shell>,
    game: Option<String>,
    profile: Option<deck16_core::controls::Profile>,
) -> Result<deck16_core::controls::Controls, ErrorInfo> {
    shell.set_controls(game, profile)
}

/// The controllers that are connected.
#[tauri::command]
fn pads() -> Vec<pad::Pad> {
    pad::connected()
}

/// Waits for the next button pressed on a controller, a few seconds at most.
#[tauri::command]
async fn pad_press() -> Option<deck16_core::controls::Control> {
    tauri::async_runtime::spawn_blocking(|| pad::next_press(std::time::Duration::from_secs(8)))
        .await
        .ok()
        .flatten()
}

/// Fetches the pictures of The Vault and those named ahead, in the
/// background, once per run.
#[tauri::command]
fn warm_pictures(app: AppHandle, names: Vec<String>) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(move || app.state::<Shell>().warm_pictures(&names));
    });
}

/// Answers when the game Deck16 started has ended, which may take hours.
#[tauri::command]
async fn wait_for_game(
    app: AppHandle,
    shell: State<'_, Shell>,
) -> Result<Option<GameEnd>, ErrorInfo> {
    let session = shell.session();
    let end = tauri::async_runtime::spawn_blocking(move || session.wait()).await;
    listen_for_keys(&app, false);
    Ok(end.unwrap_or_default())
}

// -------------------------------------------------------------------- set-up

/// A path from the environment, for development. Release builds ignore it:
/// there, nothing outside the app decides which catalog or data is used.
fn development_path(variable: &str) -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        std::env::var_os(variable).map(PathBuf::from)
    } else {
        None
    }
}

/// The pages the window may show: the ones built into the app, and the
/// development server while developing.
fn is_own_page(url: &Url) -> bool {
    match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) => true,
        ("http" | "https", Some("tauri.localhost")) => true,
        ("http", Some("localhost")) => tauri::is_dev() && url.port() == Some(5173),
        _ => false,
    }
}

fn picture(shell: &Shell, path: &str) -> Response<Vec<u8>> {
    let name = path.trim_start_matches('/');
    // The pictures of the mods of ModDB come with the app, beside the index.
    if let Some(file) = name.strip_prefix(MODDB_PICTURES) {
        // They are small enough for a card as they are.
        let file = file.strip_suffix("/small").unwrap_or(file);
        let found = shell
            .art(&format!("mods/moddb/{file}"))
            .ok_or(StatusCode::NOT_FOUND);
        return answer(found);
    }
    if let Some(track) = name.strip_prefix(MUSIC_PREFIX) {
        if track == "theme" {
            return answer(shell.theme_music().ok_or(StatusCode::NOT_FOUND));
        }
        // `<game>/<number>`, or `<game>/<number>/<part>` for a piece in parts.
        let mut steps = track.split('/');
        let found = (|| {
            let game = steps.next()?;
            let number = steps.next()?.parse().ok()?;
            let part = steps.next().map_or(Some(0), |part| part.parse().ok())?;
            steps.next().is_none().then_some(())?;
            shell.music(game, number, part)
        })()
        .ok_or(StatusCode::NOT_FOUND);
        return answer(found);
    }
    let found = match name.strip_prefix(VAULT_PREFIX) {
        Some(name) => shell.vault_picture(name).map_err(|error| match error {
            VaultError::Unknown(_) => StatusCode::NOT_FOUND,
            // Another try may bring it.
            _ => StatusCode::BAD_GATEWAY,
        }),
        None => shell.art(name).ok_or(StatusCode::NOT_FOUND),
    };
    answer(found)
}

fn answer(found: Result<Art, StatusCode>) -> Response<Vec<u8>> {
    let (status, media_type, bytes) = match found {
        Ok(art) => (StatusCode::OK, art.media_type, art.bytes),
        Err(status) => (status, "text/plain", Vec::new()),
    };
    // What did not come may come the next time.
    let keep = if status == StatusCode::OK {
        "max-age=3600"
    } else {
        "no-store"
    };
    Response::builder()
        .status(status)
        .header("Content-Type", media_type)
        .header("X-Content-Type-Options", "nosniff")
        // The page may look at the pixels, to turn a platform. No other page
        // runs in this window.
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", keep)
        .body(bytes)
        .expect("the parts of this response are valid")
}

fn window_title() -> String {
    if test_key_trusted() {
        "Deck16 (unofficial) – TEST BUILD".to_owned()
    } else if let Some(number) = deck16_core::TEST_BUILD {
        format!("Deck16 (unofficial) – Test {number}")
    } else {
        "Deck16 (unofficial)".to_owned()
    }
}

/// The little programs and libraries a Mac build carries for the games.
const HELPERS: [&str; 9] = [
    "place.exe",
    "near.dll",
    "hand.exe",
    "key.exe",
    "hold.dylib",
    "pads.dylib",
    "catch.dylib",
    "centre.dylib",
    "meter.dylib",
];

/// The folder with what came with the app. Tauri gives none where the path
/// the app was started by holds a link, because it guards a restart that
/// way; the helpers for the games would then all be missing without a word.
/// On a Mac the folder is found from the program that really runs instead.
fn resources(app: &tauri::App) -> Option<PathBuf> {
    app.path().resource_dir().ok().or_else(|| {
        let program = std::env::current_exe().ok()?.canonicalize().ok()?;
        resources_beside(&program)
    })
}

/// The resources of a Mac app, from its program with every link resolved:
/// `Deck16.app/Contents/MacOS/deck16` has them in `Contents/Resources`.
fn resources_beside(program: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let contents = program
        .parent()
        .filter(|folder| folder.ends_with("MacOS"))?;
    let resources = contents.parent()?.join("Resources");
    resources.is_dir().then_some(resources)
}

/// The helpers of [`HELPERS`] that are not in `resources`, for the log.
/// Other systems get none of them, and miss none.
fn missing_helpers(resources: Option<&Path>) -> Vec<&'static str> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    HELPERS
        .into_iter()
        .filter(|name| !resources.is_some_and(|folder| folder.join(name).is_file()))
        .collect()
}

fn set_up(app: &mut tauri::App, data_dir: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    // Newer versions than this Deck16 knows by itself, from the list its
    // page gave it on an earlier day. First of all: whatever asks for an
    // emulator from here on gets the same answer.
    let listed = deck16_core::listed::start(&data_dir);
    let built_in_catalog = match development_path("DECK16_BUILT_IN_CATALOG") {
        Some(file) => Cow::Owned(std::fs::read(file)?),
        None => Cow::Borrowed(bundled_catalog()),
    };
    let mut art_folders: Vec<PathBuf> = development_path("DECK16_ART_DIR").into_iter().collect();
    art_folders.push(data_dir.join(ART_DIR_NAME));
    let resources = resources(app);
    if let Some(resources) = &resources {
        art_folders.push(resources.join(ART_DIR_NAME));
        deck16_core::wine::set_placer(resources.join("place.exe"));
        deck16_core::wine::set_nearer(resources.join("near.dll"));
        deck16_core::wine::set_cover(resources.join("cover.dll"));
        deck16_core::wine::set_hand(resources.join("hand.exe"));
        deck16_core::wine::set_locker(resources.join("key.exe"));
        deck16_core::wine::set_holder(resources.join("hold.dylib"));
        deck16_core::early_pads::set_library(resources.join("pads.dylib"));
        deck16_core::early_pads::set_catch(resources.join("catch.dylib"));
        deck16_core::early_pads::set_centre(resources.join("centre.dylib"));
        let meter = match cfg!(target_os = "linux") {
            true => "meter.so",
            false => "meter.dylib",
        };
        deck16_core::measure::set_library(resources.join(meter));
        deck16_core::play::set_line(resources.join("line.so"));
        deck16_core::play::set_pads(resources.join("pads.so"));
    }
    let missing = missing_helpers(resources.as_deref());
    deck16_core::mods::index::open_in(&art_folders);
    let shell = Shell::new(data_dir.clone(), built_in_catalog, art_folders);
    // Deck16 runs once: a second start brings the first to the front.
    if let Some(other) = shell.other_deck16() {
        if let Some(process) = other {
            game_window::bring_forward(process);
        }
        std::process::exit(0);
    }
    if let Some(number) = listed {
        shell.write(Level::Info, "versions-list-in-force", &number.to_string());
    }
    // Without them games open in another size, the pointer is not held and
    // a controller does less. Nothing on the screen says so: the log does.
    if !missing.is_empty() {
        shell.write(Level::Warning, "helpers-missing", &missing.join(" "));
    }
    app.manage(shell);
    // The start screen's title is fetched at once if it is missing, so that
    // it is there soon after the window.
    let handle = app.handle().clone();
    std::thread::spawn(move || handle.state::<Shell>().start_theme());
    // A setup from last time has ended by now, and what a run that was
    // killed left lies there for nothing. Large folders take a while.
    let left = app.state::<Shell>().set_aside_what_was_left();
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        handle.state::<Shell>().take_away(left);
        for game in ["unreal2", "ut2003", "ut3", "ut4"] {
            deck16_core::install::own::tidy(game);
        }
    });
    // What this version of Deck16 wants newer than it is on the disk comes
    // by itself, a little after the window, and the version before stays.
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        handle.state::<Shell>().update_components();
    });
    // Deck16's own page is asked for that list once a day at most, and
    // nobody else. Without an answer everything stays as it is.
    let handle = app.handle().clone();
    let folder = data_dir.clone();
    std::thread::spawn(move || {
        deck16_core::listed::watch(&folder, |list, catalog| {
            handle.state::<Shell>().note_list(list, catalog);
        })
    });

    // Development only: opens the window with a page, such as "servers".
    let page = match std::env::var("DECK16_OPEN_PAGE") {
        Ok(page) if cfg!(debug_assertions) => WebviewUrl::App(format!("index.html#{page}").into()),
        _ => WebviewUrl::default(),
    };
    let builder = WebviewWindowBuilder::new(app, WINDOW, page)
        .title(window_title())
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .center()
        .visible(false)
        .theme(Some(tauri::Theme::Dark))
        // The colour of the interface, so that nothing flashes white.
        .background_color(Color(7, 9, 12, 255))
        .general_autofill_enabled(false)
        // On Windows the page would otherwise answer the keys of a browser:
        // Shift+Esc, the way out of a game, opened its task manager.
        .browser_accelerator_keys(false)
        .devtools(cfg!(debug_assertions))
        .on_navigation(is_own_page)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    let window = builder.build()?;
    window_mode::set_up(&window);
    frame_rate::follow_the_display(&window);
    pick::warm(&window);
    let fullscreen = window_place::restore(&window, &data_dir);
    // Shown when the interface says it has drawn itself (`window_ready`).
    window.manage(Opening {
        fullscreen,
        opened: AtomicBool::new(false),
    });
    let late = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(OPENS_AT_LATEST);
        open_window(&late);
    });
    let asked = window.clone();
    game_window::on_keys(move || ask_to_leave(&asked));
    pad::prepare();
    // Whoever holds Alt and F4 a moment too long to end a game means only the
    // game, and Deck16 is in front the moment it is gone.
    #[cfg(windows)]
    {
        const TOO_SOON: Duration = Duration::from_millis(1500);
        let session = window.state::<Shell>().session();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if session.ended_within(TOO_SOON) {
                    api.prevent_close();
                }
            }
        });
    }
    // Where the sound goes may change at any time, with a game or without:
    // one watcher for as long as Deck16 runs.
    #[cfg(target_os = "macos")]
    {
        let window = window.clone();
        std::thread::spawn(move || {
            sound::watch(|| window.state::<Mode>().send(News::Sound));
        });
    }
    // A disc somebody puts into the drive. Development only: an image that
    // was opened counts too.
    let images = cfg!(debug_assertions) && std::env::var_os("DECK16_DISC_IMAGES").is_some();
    std::thread::spawn(move || {
        let mut watcher = deck16_core::drive::Watcher::new(images);
        loop {
            if let Some(discs) = watcher.look() {
                if window.state::<Shell>().note_discs(&discs) {
                    window.state::<Mode>().send(News::Disc);
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    Ok(())
}

/// Runs the app until its window is closed.
pub fn run() {
    let data_dir = match development_path("DECK16_DATA_DIR") {
        Some(directory) => directory,
        None => match data_dir() {
            Ok(found) => found.path,
            Err(error) => {
                eprintln!("Deck16 cannot start: {error}");
                std::process::exit(1);
            }
        },
    };

    let log = Log::in_data_dir(&data_dir);
    let mode = graphics::choose(
        std::env::var("DECK16_GRAPHICS").ok().as_deref(),
        &log.read_last(graphics::ENTRIES_TO_READ).unwrap_or_default(),
        deck16_core::APP_VERSION,
    );
    #[cfg(target_os = "linux")]
    graphics::prepare(mode);
    let _ = log.write(
        Level::Info,
        graphics::OPENING,
        &graphics::opening_message(mode, deck16_core::APP_VERSION),
    );

    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(ART_SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(picture(&app.state::<Shell>(), request.uri().path()));
            });
        })
        .invoke_handler(tauri::generate_handler![
            soundtrack,
            start_theme,
            start,
            set_setting,
            diagnostics_report,
            save_report,
            graphics_cards,
            third_party_licenses,
            open_link,
            report_problem,
            server_list,
            stored_servers,
            ping_servers,
            visit_server,
            quick_server,
            saved_servers,
            set_favourite,
            enter_server,
            forget_server,
            installed_games,
            install_plan,
            choose_disc,
            choose_own,
            removal_plan,
            remove_game,
            remove_hd_textures,
            find_pack,
            components,
            choose_version,
            take_former_saves,
            look_dropped,
            bring_dropped,
            cancel_dropped,
            inserted_disc,
            read_disc,
            finish_discs,
            drop_discs,
            consoles,
            choose_console,
            choose_console_way,
            choose_tried,
            choose_former,
            remove_tried,
            choose_console_picture,
            show_game,
            free_space,
            storage,
            clear_storage,
            install,
            cancel_install,
            make_ready,
            setup_open,
            show_setup,
            set_key,
            takes_key,
            mods_search,
            mods_news,
            mod_details,
            mods_bringing,
            server_needs,
            server_files,
            server_files_fetch,
            mods_library,
            mods_refresh,
            mod_fetch,
            cancel_mod,
            mod_switch,
            mod_lacks,
            mod_remove,
            mod_readme,
            mods_set,
            open_mod_page,
            styles,
            set_style,
            set_tuning,
            set_profile,
            play,
            wait_for_game,
            return_to_game,
            end_game,
            follow_window,
            set_fullscreen,
            window_ready,
            drag_window,
            window_action,
            warm_pictures,
            demos,
            quick_start,
            show_demo,
            demo_key,
            demo_lacks,
            demo_fetch,
            rename_demo,
            trash_demo,
            measured,
            fine,
            set_fine,
            expert_files,
            expert_read,
            expert_usual,
            expert_save,
            expert_restore,
            expert_open,
            mods_everywhere,
            controls,
            set_controls,
            pads,
            pad_press,
        ])
        .setup(move |app| set_up(app, data_dir))
        .build(tauri::generate_context!())
        .expect("the app window cannot be opened")
        .run(|app, event| {
            // Quitting from the menu does not close the window first.
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                if let Some(keeper) = app.try_state::<window_place::Keeper>() {
                    keeper.save();
                }
            }
            if let (tauri::RunEvent::Exit, Some(shell)) = (event, app.try_state::<Shell>()) {
                shell.close();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Mac app in a folder of its own, with one helper in it.
    #[cfg(target_os = "macos")]
    fn app_in(folder: &Path) -> PathBuf {
        let contents = folder.join("Deck16.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::create_dir_all(contents.join("Resources")).unwrap();
        std::fs::write(contents.join("MacOS/deck16"), "").unwrap();
        std::fs::write(contents.join("Resources/place.exe"), "").unwrap();
        contents
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn an_app_started_through_a_link_finds_what_came_with_it() {
        let folder = tempfile::tempdir().unwrap();
        let contents = app_in(&folder.path().join("real"));
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(folder.path().join("real"), &link).unwrap();
        let started = link.join("Deck16.app/Contents/MacOS/deck16");
        let found = resources_beside(&started.canonicalize().unwrap()).unwrap();
        assert_eq!(found, contents.join("Resources").canonicalize().unwrap());
        assert!(found.join("place.exe").is_file());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_program_outside_an_app_has_no_resources_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("debug")).unwrap();
        std::fs::create_dir_all(folder.path().join("Resources")).unwrap();
        assert_eq!(resources_beside(&folder.path().join("debug/deck16")), None);
        // An app whose resources are gone gives none either.
        let contents = app_in(folder.path());
        std::fs::remove_dir_all(contents.join("Resources")).unwrap();
        assert_eq!(resources_beside(&contents.join("MacOS/deck16")), None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_log_gets_every_helper_that_is_not_there() {
        assert_eq!(missing_helpers(None), HELPERS.to_vec());
        let folder = tempfile::tempdir().unwrap();
        let resources = app_in(folder.path()).join("Resources");
        let missing = missing_helpers(Some(&resources));
        assert_eq!(missing.len(), HELPERS.len() - 1);
        assert!(!missing.contains(&"place.exe"));
        for name in HELPERS {
            std::fs::write(resources.join(name), "").unwrap();
        }
        assert!(missing_helpers(Some(&resources)).is_empty());
    }

    #[test]
    fn the_window_stays_on_its_own_pages() {
        for own in ["tauri://localhost/", "http://tauri.localhost/index.html"] {
            assert!(is_own_page(&own.parse().unwrap()), "{own}");
        }
        for foreign in [
            "https://example.org/",
            "https://localhost.example.org/",
            "http://tauri.localhost.example.org/",
            "file:///etc/hosts",
            "about:blank",
            "data:text/html,x",
            "deck16-art://localhost/a.jpg",
        ] {
            assert!(!is_own_page(&foreign.parse().unwrap()), "{foreign}");
        }
    }

    #[test]
    fn pictures_have_a_type_and_missing_ones_are_not_found() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.webp"), b"picture").unwrap();
        let shell = Shell::new(
            dir.path().join("data"),
            Cow::Borrowed(b""),
            vec![dir.path().to_owned()],
        );
        let found = picture(&shell, "/a.webp");
        assert_eq!(found.status(), StatusCode::OK);
        assert_eq!(found.headers()["Content-Type"], "image/webp");
        assert_eq!(found.body(), b"picture");
        for missing in ["/b.webp", "/../a.webp", "/%2e%2e/a.webp", "/", ""] {
            assert_eq!(picture(&shell, missing).status(), StatusCode::NOT_FOUND);
        }
    }

    #[test]
    fn the_configuration_agrees_with_the_core() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], deck16_core::APP_ID);
        let package: serde_json::Value =
            serde_json::from_str(include_str!("../../../ui/package.json")).unwrap();
        assert_eq!(package["version"], deck16_core::APP_VERSION);

        // The rules for the page: nothing from elsewhere, nothing inline.
        // WebAssembly may be compiled, for the player of the games' music;
        // JavaScript from text may not.
        let csp = config["app"]["security"]["csp"].as_object().unwrap();
        assert_eq!(csp["default-src"], "'none'");
        assert_eq!(csp["script-src"], "'self' 'wasm-unsafe-eval'");
        for (directive, sources) in csp {
            let sources = sources.as_str().unwrap().replace("'wasm-unsafe-eval'", "");
            for word in ["unsafe", "*", "https:", "data:", "blob:"] {
                assert!(!sources.contains(word), "{directive} {sources}");
            }
        }
    }
}
