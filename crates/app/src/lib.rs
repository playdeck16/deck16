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

mod graphics;
mod shell;

pub use shell::{links, Shell, Start, ERROR_CODES};

use deck16_core::api::ErrorInfo;
use deck16_core::art::ART_DIR_NAME;
use deck16_core::catalog::{bundled_catalog, test_key_trusted};
use deck16_core::diagnostics::Diagnostics;
use deck16_core::log::{Level, Log};
use deck16_core::paths::data_dir;
use deck16_core::settings::Settings;
use std::borrow::Cow;
use std::path::PathBuf;
use tauri::http::{Response, StatusCode};
use tauri::utils::config::Color;
use tauri::webview::NewWindowResponse;
use tauri::{Manager, State, Url, WebviewUrl, WebviewWindowBuilder};

/// The address scheme of the pictures: `deck16-art://localhost/box/x.jpg`.
const ART_SCHEME: &str = "deck16-art";
const WINDOW: &str = "main";

/// Every piece of foreign software in the app, with its license text.
const THIRD_PARTY_LICENSES: &str = include_str!("../../../licenses/THIRD-PARTY-APP.txt");

// ------------------------------------------------------------------ commands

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

#[tauri::command(async)]
fn third_party_licenses() -> &'static str {
    THIRD_PARTY_LICENSES
}

#[tauri::command(async)]
fn open_link(shell: State<'_, Shell>, name: String) -> Result<(), ErrorInfo> {
    shell.open_link(&name, |address| open::that_detached(address))
}

#[tauri::command(async)]
fn report_problem(shell: State<'_, Shell>, message: String) {
    shell.report_problem(&message);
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
    let (status, media_type, bytes) = match shell.art(name) {
        Some(art) => (StatusCode::OK, art.media_type, art.bytes),
        None => (StatusCode::NOT_FOUND, "text/plain", Vec::new()),
    };
    Response::builder()
        .status(status)
        .header("Content-Type", media_type)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "max-age=3600")
        .body(bytes)
        .expect("the parts of this response are valid")
}

fn window_title() -> &'static str {
    if test_key_trusted() {
        "Deck16 (unofficial) – TEST BUILD"
    } else {
        "Deck16 (unofficial)"
    }
}

fn set_up(app: &mut tauri::App, data_dir: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let built_in_catalog = match development_path("DECK16_BUILT_IN_CATALOG") {
        Some(file) => Cow::Owned(std::fs::read(file)?),
        None => Cow::Borrowed(bundled_catalog()),
    };
    let mut art_folders: Vec<PathBuf> = development_path("DECK16_ART_DIR").into_iter().collect();
    art_folders.push(data_dir.join(ART_DIR_NAME));
    if let Ok(resources) = app.path().resource_dir() {
        art_folders.push(resources.join(ART_DIR_NAME));
    }
    app.manage(Shell::new(data_dir, built_in_catalog, art_folders));

    WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::default())
        .title(window_title())
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .center()
        .theme(Some(tauri::Theme::Dark))
        // The colour of the interface, so that nothing flashes white.
        .background_color(Color(7, 9, 12, 255))
        .general_autofill_enabled(false)
        .devtools(cfg!(debug_assertions))
        .on_navigation(is_own_page)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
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
            start,
            set_setting,
            diagnostics_report,
            third_party_licenses,
            open_link,
            report_problem,
        ])
        .setup(move |app| set_up(app, data_dir))
        .run(tauri::generate_context!())
        .expect("the app window cannot be opened");
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let csp = config["app"]["security"]["csp"].as_object().unwrap();
        assert_eq!(csp["default-src"], "'none'");
        for (directive, sources) in csp {
            let sources = sources.as_str().unwrap();
            for word in ["unsafe", "*", "https:", "data:", "blob:"] {
                assert!(!sources.contains(word), "{directive} {sources}");
            }
        }
    }
}
