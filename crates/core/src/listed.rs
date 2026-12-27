// SPDX-License-Identifier: GPL-3.0-only

//! The list of newer versions from Deck16's own page.
//!
//! Which emulators Deck16 fetches, and in which version, is fixed in the
//! program. Between two releases of Deck16 its page can name newer ones in a
//! small list. The list travels as the catalog does, as a signed envelope
//! ([`crate::catalog::envelope`]) under the keys that are fixed in the
//! program, and what it names is fetched as everything else is: from the
//! place of its maker, counted only with the right size and SHA-256, beside
//! the version before it, which stays for the way back ([`crate::versions`]).
//!
//! Deck16 asks its page for the list at most once a day, and asks nobody
//! else: no other project, and no address that counts who asks. The hour
//! moves a little with every day and differs from machine to machine. A list
//! that has not changed is not sent again. Whatever goes wrong, a page that
//! cannot be reached or a list that is refused, is tried again the next day
//! and not before, and Deck16 goes on with what it has. A list that came in
//! counts from the next start, so nothing changes under a game that runs.
//!
//! Patches of the games are in the catalog, which is signed by itself. The
//! list only says where on the page a newer catalog lies; that is fetched
//! once, on the day the list is asked for, and accepted as any catalog is
//! ([`crate::catalog::CatalogStore::accept`]).

use serde::{Deserialize, Serialize};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::catalog::state::load_sequence;
use crate::catalog::{
    open_envelope, trusted_catalog_keys, CatalogError, CatalogStore, TrustedKey, MAX_ENVELOPE_BYTES,
};
use crate::emulator::Build;
use crate::web::{self, Again, WebError};

/// `content_type` of the list in its envelope.
pub const CONTENT_TYPE_VERSIONS: &str = "versions";
/// The form of the list this program reads.
pub const SCHEMA_VERSION: u32 = 1;
/// The number of the list that was in force when this program was made. Its
/// versions are the ones fixed in the program, so only a later list has
/// anything to say.
pub const BUILT_IN_SEQUENCE: u64 = 0;
/// Deck16's own page. Nothing else is ever asked for a list or a catalog.
pub const PAGE: &str = "https://playdeck16.github.io/";
/// Where the list is published: a file on that page.
pub const LIST_ADDRESS: &str = "https://playdeck16.github.io/versions.signed.json";
/// A list is a few kilobytes. Anything far beyond that is not one.
pub const MAX_LIST_BYTES: usize = 256 * 1024;
/// The list in force, in Deck16's data directory, as it came.
pub const LIST_FILE_NAME: &str = "versions.signed.json";
/// When the page is asked next, and what it said last time.
pub const STATE_FILE_NAME: &str = "versions-list.json";

const DAY: u64 = 24 * 60 * 60;
/// Added to the day between two questions, at random, so that the hour
/// wanders and the machines do not all ask at once.
const SPREAD: u64 = 4 * 60 * 60;
/// How long after its very first start a program asks first: it is as new
/// as its list then.
const FIRST_WAIT: (u64, u64) = (2 * 60, 62 * 60);

/// The list, as far as this program reads it. What it does not know it
/// leaves alone, so a later form can say more to a later program.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct List {
    pub schema_version: u32,
    /// Counts up with every list that is published.
    pub sequence: u64,
    /// The day it was published, for people who read it.
    #[serde(default)]
    pub published: String,
    #[serde(default)]
    pub emulators: Vec<Listed>,
    /// Where a newer catalog lies, as [`CatalogAt`].
    #[serde(default)]
    pub catalog: Option<serde_json::Value>,
    /// The newest Deck16 there is, as [`AppAt`].
    #[serde(default)]
    pub deck16: Option<serde_json::Value>,
}

/// The newest Deck16. Only its version: where to get it is fixed in the
/// program, which shows a link to its own page and fetches nothing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct AppAt {
    version: String,
}

/// A catalog on Deck16's page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CatalogAt {
    /// Its number, so that nobody fetches what is at hand already.
    pub sequence: u64,
    pub url: String,
}

impl List {
    /// The newest Deck16 the list knows of. None if it names none, or
    /// something that is no version.
    pub fn app(&self) -> Option<semver::Version> {
        let at: AppAt = serde_json::from_value(self.deck16.clone()?).ok()?;
        semver::Version::parse(&at.version).ok()
    }

    /// That version, if it is newer than `app`.
    pub fn newer_than(&self, app: &semver::Version) -> Option<semver::Version> {
        self.app().filter(|listed| listed > app)
    }

    /// The catalog the list points to. None if it names none, or one that
    /// is not on Deck16's own page.
    pub fn catalog(&self) -> Option<CatalogAt> {
        let at: CatalogAt = serde_json::from_value(self.catalog.clone()?).ok()?;
        let file = at.url.strip_prefix(PAGE)?;
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/');
        (is_inside(file) && file.chars().all(plain)).then_some(at)
    }

    /// What in the list no program could use, in words for the one who is
    /// about to sign it.
    pub fn problems(&self, known: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut problems = Vec::new();
        if self.schema_version != SCHEMA_VERSION {
            problems.push(format!(
                "form {} is not {SCHEMA_VERSION}",
                self.schema_version
            ));
        }
        // Nothing above the number this program was made with.
        if self.sequence.saturating_sub(BUILT_IN_SEQUENCE) == 0 {
            problems.push(format!(
                "number {} says nothing to any program",
                self.sequence
            ));
        }
        if self.catalog.is_some() && self.catalog().is_none() {
            problems.push(format!("the catalog is not a file with a number on {PAGE}"));
        }
        if self.deck16.is_some() && self.app().is_none() {
            problems.push("the newest Deck16 has no version like 1.2.3".to_owned());
        }
        for (index, listed) in self.emulators.iter().enumerate() {
            let name = &listed.id;
            if !known(name) {
                problems.push(format!("\"{name}\" is no emulator of Deck16"));
            }
            if self.emulators[..index]
                .iter()
                .any(|other| other.id == *name)
            {
                problems.push(format!("\"{name}\" is listed twice"));
            }
            let bound = |text: &Option<String>| {
                let text = text.as_deref();
                text.is_none_or(|text| semver::Version::parse(text).is_ok())
            };
            if !bound(&listed.from_app) || !bound(&listed.to_app) || listed.to_app.is_none() {
                problems.push(format!(
                    "\"{name}\": to_app, and from_app if it is there, are versions of Deck16"
                ));
            }
            match listed.builds() {
                None => problems.push(format!(
                    "\"{name}\": the version or one of its files is not what it has to be"
                )),
                Some(builds) => {
                    for build in builds {
                        let version = build.version.as_deref().unwrap_or(&listed.version);
                        if !build.url.contains(version) {
                            let url = &build.url;
                            problems.push(format!("\"{name}\": {url} is not version {version}"));
                        }
                    }
                }
            }
        }
        problems
    }
}

/// A newer version of one program.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Listed {
    /// The name the program has in Deck16, such as `xemu`.
    pub id: String,
    pub version: String,
    /// The versions of Deck16 it was tried with, the first and the last.
    /// No other takes it: a later Deck16 comes with what it was tried with
    /// itself. Without a first one every earlier Deck16 takes it.
    #[serde(default)]
    pub from_app: Option<String>,
    #[serde(default)]
    pub to_app: Option<String>,
    /// Its files, each as in Deck16's own list of emulators.
    #[serde(default)]
    pub builds: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Header {
    schema_version: u32,
    sequence: u64,
}

impl Listed {
    /// Whether it was tried with this version of Deck16.
    pub fn is_for(&self, app: &semver::Version) -> bool {
        let bound = |text: &Option<String>| match text {
            Some(text) => semver::Version::parse(text).map(Some),
            None => Ok(None),
        };
        match (bound(&self.from_app), bound(&self.to_app)) {
            (Ok(from), Ok(Some(to))) => from.is_none_or(|from| *app >= from) && *app <= to,
            // A bound nobody can read keeps the version out, and so does
            // none at all.
            _ => false,
        }
    }

    /// Its files, if every one of them is what a file of an emulator has to
    /// be. One that is not keeps the whole version out: half of a release
    /// is none.
    pub fn builds(&self) -> Option<Vec<Build>> {
        if !is_version(&self.version) || self.builds.is_empty() {
            return None;
        }
        let mut builds = Vec::new();
        for build in &self.builds {
            let build: Build = serde_json::from_value(build.clone()).ok()?;
            let version = build.version.as_deref().unwrap_or(&self.version);
            let mut places = std::iter::once(&build.url).chain(&build.mirrors);
            let fits = is_version(version)
                && places.all(|url| url.starts_with("https://"))
                && build.sha256.len() == 64
                && build.sha256.bytes().all(|c| c.is_ascii_hexdigit())
                && build.size > 1_000_000
                && !build.arch.is_empty()
                && is_inside(&build.program);
            if !fits {
                return None;
            }
            builds.push(build);
        }
        Some(builds)
    }
}

/// A version becomes part of the name of a folder, so it is a plain word.
fn is_version(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-');
    (1..=40).contains(&text.len())
        && text.chars().all(plain)
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        // The folder with that name holds the settings and saves.
        && text != "data"
}

/// A file inside the folder of a program, named from that folder.
fn is_inside(program: &str) -> bool {
    !program.is_empty()
        && !program.contains('\\')
        && program
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Why a list was not taken.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    /// The envelope is not one, or not signed by a key this program trusts.
    #[error("{}", of_a_list(.0))]
    Envelope(#[from] CatalogError),
    #[error("the list of versions cannot be read: {0}")]
    Malformed(String),
    #[error("the list of versions is written for a newer Deck16 (form {found}, this one reads {supported})")]
    TooNew { found: u32, supported: u32 },
    #[error(
        "the list of versions is not newer than what is at hand (number {found}, at hand {seen})"
    )]
    NotNewer { found: u64, seen: u64 },
    #[error("the list of versions cannot be kept: {0}")]
    NotKept(String),
}

/// What is wrong with an envelope, said of a list: the checks are the
/// catalog's own, and so are their words.
fn of_a_list(error: &CatalogError) -> String {
    error
        .to_string()
        .replace("not a catalog", "not a list of versions")
        .replace("the catalog", "the list of versions")
        .replace("a catalog", "a list of versions")
}

impl ListError {
    /// Stable identifier of the reason.
    pub fn code(&self) -> &'static str {
        match self {
            ListError::Envelope(error) => error.code(),
            ListError::Malformed(_) => "list-malformed",
            ListError::TooNew { .. } => "list-too-new",
            ListError::NotNewer { .. } => "list-not-newer",
            ListError::NotKept(_) => "list-not-kept",
        }
    }
}

/// What a list must satisfy to be taken.
#[derive(Debug, Clone)]
pub struct Policy {
    /// Keys whose signature is accepted. One valid signature is enough.
    pub trusted_keys: Vec<TrustedKey>,
    /// A list counts only if its number is above this one.
    pub built_in: u64,
}

impl Policy {
    /// The policy of this build: its compiled-in keys and the list it was
    /// made with.
    pub fn for_this_build() -> Self {
        Self {
            trusted_keys: trusted_catalog_keys(),
            built_in: BUILT_IN_SEQUENCE,
        }
    }
}

/// Checks a signed list and answers with what it says. Nothing in it is
/// believed before its signature has been verified, and it counts only if
/// its number is above `seen`.
pub fn verify(envelope_bytes: &[u8], policy: &Policy, seen: u64) -> Result<List, ListError> {
    let (payload, _) = open_envelope(
        envelope_bytes,
        CONTENT_TYPE_VERSIONS,
        &policy.trusted_keys,
        MAX_LIST_BYTES,
    )?;
    let malformed = |error: serde_json::Error| ListError::Malformed(error.to_string());
    let header: Header = serde_json::from_slice(&payload).map_err(malformed)?;
    if header.schema_version > SCHEMA_VERSION {
        return Err(ListError::TooNew {
            found: header.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    if header.schema_version < SCHEMA_VERSION {
        return Err(ListError::Malformed(format!(
            "form {} was never published",
            header.schema_version
        )));
    }
    let seen = seen.max(policy.built_in);
    if header.sequence <= seen {
        return Err(ListError::NotNewer {
            found: header.sequence,
            seen,
        });
    }
    serde_json::from_slice(&payload).map_err(malformed)
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    /// The number of the list that was taken last.
    #[serde(default)]
    sequence: u64,
    /// The mark the page gave that file, to ask with next time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<String>,
    /// Not before this second, counted from 1970.
    #[serde(default)]
    next_check: u64,
}

impl State {
    /// A file that cannot be read counts as none: the list at hand is
    /// checked on its own at every start, and the page is asked a day later.
    fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join(STATE_FILE_NAME))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// A list counts if its number is above this one: the number of the
    /// list at hand. One that is gone from the disk may come again.
    fn above(&self, data_dir: &Path) -> u64 {
        match data_dir.join(LIST_FILE_NAME).is_file() {
            true => self.sequence,
            false => self.sequence.saturating_sub(1),
        }
    }

    fn save(&self, data_dir: &Path) -> io::Result<()> {
        let mut text = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        text.push(b'\n');
        replace(&data_dir.join(STATE_FILE_NAME), &text)
    }
}

/// Writes a file in one step, so that a crash cannot leave half of it.
fn replace(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let fresh = file.with_extension("json.new");
    fs::write(&fresh, bytes)?;
    crate::patient::rename(fresh, file)
}

/// The list at hand on this machine, checked again as on the day it came.
/// None if there is none, or it says nothing the program does not know, or
/// it is not the one that was taken last.
pub fn kept(data_dir: &Path, policy: &Policy) -> Option<List> {
    let bytes = fs::read(data_dir.join(LIST_FILE_NAME)).ok()?;
    let taken = State::load(data_dir).sequence;
    verify(&bytes, policy, taken.saturating_sub(1)).ok()
}

/// Checks a list against the one taken last and keeps it, in that order.
/// What is noted of it is for the caller to save.
fn take(
    data_dir: &Path,
    policy: &Policy,
    state: &mut State,
    envelope_bytes: &[u8],
) -> Result<u64, ListError> {
    let list = verify(envelope_bytes, policy, state.above(data_dir))?;
    replace(&data_dir.join(LIST_FILE_NAME), envelope_bytes)
        .map_err(|error| ListError::NotKept(error.to_string()))?;
    state.sequence = list.sequence;
    Ok(list.sequence)
}

/// Takes a list that arrived another way than from the page, such as from
/// a file, exactly as one from the page is taken. Answers with its number;
/// it counts from the next start.
pub fn accept(data_dir: &Path, policy: &Policy, envelope_bytes: &[u8]) -> Result<u64, ListError> {
    let mut state = State::load(data_dir);
    let number = take(data_dir, policy, &mut state, envelope_bytes)?;
    // The mark the page gave its list belongs to that one.
    state.mark = None;
    state
        .save(data_dir)
        .map_err(|error| ListError::NotKept(error.to_string()))?;
    Ok(number)
}

static IN_FORCE: OnceLock<Option<List>> = OnceLock::new();

/// Puts the list at hand in force for this run of the program. To be called
/// once, before anything asks for an emulator. Answers with its number.
pub fn start(data_dir: &Path) -> Option<u64> {
    let list = IN_FORCE.get_or_init(|| kept(data_dir, &Policy::for_this_build()));
    list.as_ref().map(|list| list.sequence)
}

/// The list in force. None where [`start`] was not called, as in tests and
/// in tools that work with the versions fixed in the program.
pub(crate) fn in_force() -> Option<&'static List> {
    IN_FORCE.get().and_then(Option::as_ref)
}

/// A Deck16 newer than this one, if the list in force knows of one: its
/// version. Nothing is asked for it; the list came with the daily look.
pub fn newer_app() -> Option<String> {
    let newer = in_force()?.newer_than(&crate::app_version())?;
    Some(newer.to_string())
}

/// How asking for the list went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// A day has not passed. Nobody was asked.
    NotDue,
    /// The page has the list that is at hand.
    Same,
    /// A newer list came and counts from the next start: its number.
    Taken(u64),
    /// What came was not taken, or could not be kept.
    Refused(String),
    /// The page did not answer with a list.
    Unreachable(String),
}

/// Asks the page for the list if a day has passed since the last time, and
/// keeps a newer one. `now` in seconds since 1970, `chance` any number that
/// differs from machine to machine and from day to day. `ask` fetches the
/// list unless it still has the mark it is given, and is called once at
/// most.
pub fn check(
    data_dir: &Path,
    policy: &Policy,
    now: u64,
    chance: u64,
    ask: impl FnOnce(Option<&str>) -> Result<Again, WebError>,
) -> Checked {
    let mut state = State::load(data_dir);
    // No time noted yet: the very first start, or a note nobody can read.
    if state.next_check == 0 {
        state.next_check = now + FIRST_WAIT.0 + chance % (FIRST_WAIT.1 - FIRST_WAIT.0);
        let _ = state.save(data_dir);
        return Checked::NotDue;
    }
    // A time further away than a question can be put off is a clock that
    // was wrong, and would keep the page unasked for as long.
    let due = now >= state.next_check || state.next_check - now > DAY + SPREAD;
    if !due {
        return Checked::NotDue;
    }
    // The next time is written down before anyone is asked: whatever comes
    // of the question, a day passes before the next one.
    state.next_check = now + DAY + chance % SPREAD;
    if let Err(error) = state.save(data_dir) {
        return Checked::Refused(format!("cannot note when the list was asked for: {error}"));
    }
    // The mark of a list that is gone from the disk would only keep it away.
    let at_hand = state.above(data_dir) == state.sequence;
    let (bytes, mark) = match ask(state.mark.as_deref().filter(|_| at_hand)) {
        Ok(Again::New { bytes, mark }) => (bytes, mark),
        Ok(Again::Same) => return Checked::Same,
        Err(error) => return Checked::Unreachable(error.to_string()),
    };
    match take(data_dir, policy, &mut state, &bytes) {
        Ok(number) => {
            state.mark = mark;
            match state.save(data_dir) {
                Ok(()) => Checked::Taken(number),
                Err(error) => Checked::Refused(format!("cannot note the list: {error}")),
            }
        }
        // The page still has the list at hand, under another mark.
        Err(ListError::NotNewer { .. }) => {
            state.mark = mark;
            let _ = state.save(data_dir);
            Checked::Same
        }
        Err(error) => Checked::Refused(format!("{} ({})", error, error.code())),
    }
}

/// How fetching the catalog went that the list points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogChecked {
    /// A newer catalog came and counts from the next start: its number.
    Taken(u64),
    /// It did not come, or was not accepted.
    Refused(String),
}

/// Fetches the catalog the list at hand points to, if that is newer than
/// the last one accepted here. Only for the moment after the page was asked
/// for the list ([`check`] answered with something other than
/// [`Checked::NotDue`]), which keeps it to once a day. `fetch` is given the
/// address and is called once at most. None where there is nothing to fetch.
pub fn newer_catalog(
    data_dir: &Path,
    policy: &Policy,
    fetch: impl FnOnce(&str) -> Result<Vec<u8>, WebError>,
) -> Option<CatalogChecked> {
    let at = kept(data_dir, policy)?.catalog()?;
    let store = CatalogStore::new(data_dir);
    // A record nobody can read is for the start of the program to put right.
    let seen = load_sequence(&store.state_file()).ok()?;
    if at.sequence <= seen {
        return None;
    }
    let checked = match fetch(&at.url) {
        Err(error) => CatalogChecked::Refused(error.to_string()),
        Ok(bytes) => match store.accept(&bytes) {
            Ok(verified) => CatalogChecked::Taken(verified.catalog.sequence),
            Err(error) => CatalogChecked::Refused(format!("{} ({})", error, error.code())),
        },
    };
    Some(checked)
}

/// A number that differs from start to start and from machine to machine.
pub fn chance() -> u64 {
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

/// Whether the page may be asked: not where somebody turned the daily look
/// off, and not where nobody can read what they chose.
fn wanted(data_dir: &Path) -> bool {
    crate::settings::load(data_dir).is_ok_and(|settings| settings.asks_for_versions())
}

/// One look: asks the page if that is wanted and a day has passed, and
/// then for the catalog the list points to. None where nobody was asked.
/// `ask` and `fetch` as in [`check`] and [`newer_catalog`].
pub fn look(
    data_dir: &Path,
    policy: &Policy,
    now: u64,
    chance: u64,
    ask: impl FnOnce(Option<&str>) -> Result<Again, WebError>,
    fetch: impl FnOnce(&str) -> Result<Vec<u8>, WebError>,
) -> Option<(Checked, Option<CatalogChecked>)> {
    // Turned off, nothing is written down either: turned on again, the
    // page is asked as soon as the day it was last asked is over.
    if !wanted(data_dir) {
        return None;
    }
    let checked = check(data_dir, policy, now, chance, ask);
    if checked == Checked::NotDue {
        return None;
    }
    let catalog = newer_catalog(data_dir, policy, fetch);
    Some((checked, catalog))
}

/// Asks for the list whenever a day has passed, for as long as the program
/// runs. For a thread of its own; `tell` hears of every time the page was
/// asked, and of the catalog if one was fetched with it.
pub fn watch(data_dir: &Path, mut tell: impl FnMut(&Checked, Option<&CatalogChecked>)) -> ! {
    let policy = Policy::for_this_build();
    let mut wait = Duration::from_secs(60);
    loop {
        std::thread::sleep(wait);
        wait = Duration::from_secs(10 * 60);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        // Both from Deck16's own page, both with its name alone.
        let ask = |mark: Option<&str>| web::fetch_again(LIST_ADDRESS, mark, MAX_LIST_BYTES as u64);
        let fetch = |address: &str| match web::fetch_again(address, None, MAX_ENVELOPE_BYTES as u64)
        {
            Ok(Again::New { bytes, .. }) => Ok(bytes),
            Ok(Again::Same) => Err(WebError::Status {
                host: web::host(address),
                status: 304,
            }),
            Err(error) => Err(error),
        };
        if let Some((checked, catalog)) = look(data_dir, &policy, now, chance(), ask, fetch) {
            tell(&checked, catalog.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::envelope::{sign_payload, signing_key_from_hex};
    use crate::catalog::CONTENT_TYPE_CATALOG;
    use ed25519_dalek::SigningKey;
    use serde_json::json;
    use std::cell::Cell;

    const TEST_KEY_FILE: &str =
        include_str!("../../../testdata/keys/TEST-ONLY-catalog-signing.key");
    const NOON: u64 = 1_800_000_000;

    fn test_key() -> SigningKey {
        signing_key_from_hex(TEST_KEY_FILE).unwrap()
    }

    /// Trusts the test key by name, so the tests say the same in every build.
    fn policy() -> Policy {
        Policy {
            trusted_keys: vec![TrustedKey {
                name: "test",
                public_key: test_key().verifying_key().to_bytes(),
            }],
            built_in: 0,
        }
    }

    fn build(version: &str) -> serde_json::Value {
        json!({
            "os": "macos",
            "arch": ["arm64"],
            "url": format!("https://github.com/xemu-project/xemu/releases/download/v{version}/xemu.zip"),
            "size": 21_000_000,
            "sha256": "7c0b69484da52f3a11d35064fdcf91b0e4c3c8ed3e97d64542a8ae8b61027807",
            "program": "xemu.app/Contents/MacOS/xemu"
        })
    }

    fn document(sequence: u64, version: &str) -> serde_json::Value {
        json!({
            "schema_version": 1,
            "sequence": sequence,
            "published": "2026-12-23",
            "emulators": [{
                "id": "xemu",
                "version": version,
                "to_app": crate::APP_VERSION,
                "builds": [build(version)]
            }]
        })
    }

    fn signed_as(kind: &str, document: &serde_json::Value) -> Vec<u8> {
        let payload = serde_json::to_vec(document).unwrap();
        sign_payload(kind, &payload, &[&test_key()])
            .to_json()
            .into_bytes()
    }

    fn signed(sequence: u64, version: &str) -> Vec<u8> {
        signed_as(CONTENT_TYPE_VERSIONS, &document(sequence, version))
    }

    fn new(bytes: Vec<u8>, mark: &str) -> Result<Again, WebError> {
        Ok(Again::New {
            bytes,
            mark: Some(mark.to_owned()),
        })
    }

    /// A data directory in which the first start has been, and the first
    /// question is due.
    fn due() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let nobody = |_: Option<&str>| -> Result<Again, WebError> { panic!("asked") };
        assert_eq!(
            check(dir.path(), &policy(), NOON - DAY, 0, nobody),
            Checked::NotDue
        );
        dir
    }

    #[test]
    fn a_signed_list_is_read() {
        let list = verify(&signed(3, "0.8.142"), &policy(), 0).unwrap();
        assert_eq!((list.sequence, list.emulators.len()), (3, 1));
        let builds = list.emulators[0].builds().unwrap();
        assert_eq!(builds[0].program, "xemu.app/Contents/MacOS/xemu");
    }

    #[test]
    fn a_list_that_was_altered_or_signed_by_another_is_refused() {
        let good = signed(3, "0.8.142");
        let text = String::from_utf8(good.clone()).unwrap();
        // One letter of what is signed.
        let mut envelope: serde_json::Value = serde_json::from_str(&text).unwrap();
        let payload = envelope["payload"].as_str().unwrap();
        let other = if payload.starts_with('e') { "f" } else { "e" };
        envelope["payload"] = json!(format!("{other}{}", &payload[1..]));
        let altered = serde_json::to_vec(&envelope).unwrap();
        let error = verify(&altered, &policy(), 0).unwrap_err();
        assert_eq!(error.code(), "bad-signature");
        assert!(error
            .to_string()
            .contains("does not match the list of versions"));
        // A key this program does not know.
        let stranger = SigningKey::from_bytes(&[7; 32]);
        let payload = serde_json::to_vec(&document(3, "0.8.142")).unwrap();
        let foreign = sign_payload(CONTENT_TYPE_VERSIONS, &payload, &[&stranger]).to_json();
        let error = verify(foreign.as_bytes(), &policy(), 0).unwrap_err();
        assert_eq!(error.code(), "untrusted-signature");
        // A catalog is not a list, whoever signed it.
        let catalog = signed_as(CONTENT_TYPE_CATALOG, &document(3, "0.8.142"));
        let error = verify(&catalog, &policy(), 0).unwrap_err();
        assert_eq!(error.code(), "wrong-content-type");
        let said = "the signed document is a \"catalog\", not a list of versions";
        assert_eq!(error.to_string(), said);
        assert!(verify(b"<html>not found</html>", &policy(), 0).is_err());
    }

    #[test]
    fn an_old_list_and_one_for_a_later_program_are_refused() {
        let error = verify(&signed(3, "0.8.142"), &policy(), 3).unwrap_err();
        assert_eq!(error, ListError::NotNewer { found: 3, seen: 3 });
        let made_with_five = Policy {
            built_in: 5,
            ..policy()
        };
        let error = verify(&signed(5, "0.8.142"), &made_with_five, 0).unwrap_err();
        assert_eq!(error.code(), "list-not-newer");
        let mut later = document(4, "0.8.142");
        later["schema_version"] = json!(2);
        let error = verify(&signed_as(CONTENT_TYPE_VERSIONS, &later), &policy(), 0).unwrap_err();
        assert_eq!(error.code(), "list-too-new");
    }

    #[test]
    fn what_a_later_form_adds_is_left_alone() {
        let mut more = document(4, "0.8.142");
        more["wine"] = json!([{ "id": "wine-quick", "version": "0.8.1" }]);
        more["emulators"][0]["note"] = json!("for people");
        let list = verify(&signed_as(CONTENT_TYPE_VERSIONS, &more), &policy(), 0).unwrap();
        assert!(list.emulators[0].builds().is_some());
    }

    #[test]
    fn a_version_counts_only_with_files_that_are_what_they_have_to_be() {
        let listed = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut document = document(3, "0.8.142");
            change(&mut document["emulators"][0]);
            let list = verify(&signed_as(CONTENT_TYPE_VERSIONS, &document), &policy(), 0);
            list.unwrap().emulators.remove(0)
        };
        assert!(listed(&|_| {}).builds().is_some());
        let wrong: [&dyn Fn(&mut serde_json::Value); 10] = [
            &|it| it["version"] = json!("../../Library"),
            &|it| it["version"] = json!("data"),
            &|it| it["version"] = json!(""),
            &|it| it["builds"] = json!([]),
            &|it| it["builds"][0]["url"] = json!("http://github.com/xemu.zip"),
            &|it| it["builds"][0]["mirrors"] = json!(["ftp://elsewhere/xemu.zip"]),
            &|it| it["builds"][0]["sha256"] = json!("7c0b"),
            &|it| it["builds"][0]["size"] = json!(12),
            &|it| it["builds"][0]["program"] = json!("../../../bin/sh"),
            &|it| it["builds"][0]["unknown"] = json!(true),
        ];
        for (number, change) in wrong.iter().enumerate() {
            assert!(listed(change).builds().is_none(), "change {number}");
        }
    }

    #[test]
    fn a_version_counts_for_the_programs_it_was_tried_with() {
        let listed = |from: Option<&str>, to: Option<&str>| Listed {
            id: "xemu".to_owned(),
            version: "0.8.142".to_owned(),
            from_app: from.map(str::to_owned),
            to_app: to.map(str::to_owned),
            builds: vec![build("0.8.142")],
        };
        let app = semver::Version::new(0, 4, 2);
        assert!(listed(None, Some("0.4.2")).is_for(&app));
        assert!(listed(Some("0.4.2"), Some("0.4.2")).is_for(&app));
        assert!(listed(Some("0.3.0"), Some("0.5.0")).is_for(&app));
        assert!(!listed(Some("0.4.3"), Some("0.5.0")).is_for(&app));
        assert!(!listed(None, Some("0.4.1")).is_for(&app));
        assert!(!listed(Some("soon"), Some("0.5.0")).is_for(&app));
        // Tried with no Deck16 that is named: taken by none.
        assert!(!listed(None, None).is_for(&app));
        assert!(!listed(Some("0.3.0"), None).is_for(&app));
    }

    #[test]
    fn the_first_start_asks_nobody_and_the_first_question_comes_within_the_hour() {
        let dir = tempfile::tempdir().unwrap();
        let nobody = |_: Option<&str>| -> Result<Again, WebError> { panic!("asked") };
        for chance in [0, 1, 59 * 60, u64::MAX] {
            let _ = fs::remove_file(dir.path().join(STATE_FILE_NAME));
            assert_eq!(
                check(dir.path(), &policy(), NOON, chance, nobody),
                Checked::NotDue
            );
            let wait = State::load(dir.path()).next_check - NOON;
            assert!((FIRST_WAIT.0..FIRST_WAIT.1).contains(&wait), "{wait}");
        }
        assert_eq!(
            check(dir.path(), &policy(), NOON + 60, 0, nobody),
            Checked::NotDue
        );
        assert!(kept(dir.path(), &policy()).is_none());
    }

    #[test]
    fn a_newer_list_is_kept_and_the_page_is_asked_once_a_day() {
        let dir = due();
        let asked = Cell::new(0);
        let ask = |mark: Option<&str>| {
            asked.set(asked.get() + 1);
            assert_eq!(mark, None);
            new(signed(3, "0.8.142"), "\"one\"")
        };
        assert_eq!(
            check(dir.path(), &policy(), NOON, 77, ask),
            Checked::Taken(3)
        );
        let list = kept(dir.path(), &policy()).unwrap();
        assert_eq!(list.emulators[0].version, "0.8.142");
        let state = State::load(dir.path());
        assert_eq!(state.next_check, NOON + DAY + 77);
        assert_eq!(state.mark.as_deref(), Some("\"one\""));
        // Not again that day, however often the program looks.
        let nobody = |_: Option<&str>| -> Result<Again, WebError> { panic!("asked") };
        for later in [1, 3600, DAY + 76] {
            assert_eq!(
                check(dir.path(), &policy(), NOON + later, 0, nobody),
                Checked::NotDue
            );
        }
        // The day after, with the mark of the list at hand.
        let same = |mark: Option<&str>| {
            assert_eq!(mark, Some("\"one\""));
            Ok(Again::Same)
        };
        let next = NOON + DAY + 77;
        assert_eq!(check(dir.path(), &policy(), next, 0, same), Checked::Same);
        assert_eq!(kept(dir.path(), &policy()).unwrap().sequence, 3);
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn whatever_goes_wrong_waits_a_day_and_leaves_what_is_there() {
        let dir = due();
        let taken = |_: Option<&str>| new(signed(3, "0.8.142"), "\"one\"");
        assert_eq!(
            check(dir.path(), &policy(), NOON, 0, taken),
            Checked::Taken(3)
        );
        let nobody = |_: Option<&str>| -> Result<Again, WebError> { panic!("asked") };
        let mut now = NOON;
        let gone = |_: Option<&str>| {
            Err(WebError::Status {
                host: "playdeck16.github.io".to_owned(),
                status: 404,
            })
        };
        let stranger = SigningKey::from_bytes(&[7; 32]);
        let payload = serde_json::to_vec(&document(9, "9.9.9")).unwrap();
        let foreign = sign_payload(CONTENT_TYPE_VERSIONS, &payload, &[&stranger]).to_json();
        let forged = |_: Option<&str>| new(foreign.clone().into_bytes(), "\"two\"");
        let older = |_: Option<&str>| new(signed(2, "0.8.140"), "\"three\"");
        let page = |_: Option<&str>| new(b"<html>".to_vec(), "\"four\"");

        now += DAY;
        let checked = check(dir.path(), &policy(), now, 0, gone);
        assert!(matches!(checked, Checked::Unreachable(_)), "{checked:?}");
        assert_eq!(
            check(dir.path(), &policy(), now + 60, 0, nobody),
            Checked::NotDue
        );

        now += DAY;
        let checked = check(dir.path(), &policy(), now, 0, forged);
        assert!(matches!(checked, Checked::Refused(_)), "{checked:?}");
        assert_eq!(
            check(dir.path(), &policy(), now + 60, 0, nobody),
            Checked::NotDue
        );
        // Its mark is not remembered: the list at hand still has its own.
        assert_eq!(State::load(dir.path()).mark.as_deref(), Some("\"one\""));

        now += DAY;
        assert_eq!(check(dir.path(), &policy(), now, 0, older), Checked::Same);
        assert_eq!(
            check(dir.path(), &policy(), now + 60, 0, nobody),
            Checked::NotDue
        );

        now += DAY;
        let checked = check(dir.path(), &policy(), now, 0, page);
        assert!(matches!(checked, Checked::Refused(_)), "{checked:?}");

        let list = kept(dir.path(), &policy()).unwrap();
        assert_eq!(
            (list.sequence, list.emulators[0].version.as_str()),
            (3, "0.8.142")
        );
    }

    #[test]
    fn a_clock_that_was_wrong_does_not_silence_the_question_for_good() {
        let dir = due();
        let mut state = State::load(dir.path());
        state.next_check = NOON + 400 * DAY;
        state.save(dir.path()).unwrap();
        let same = |_: Option<&str>| Ok(Again::Same);
        assert_eq!(check(dir.path(), &policy(), NOON, 5, same), Checked::Same);
        assert_eq!(State::load(dir.path()).next_check, NOON + DAY + 5);
    }

    #[test]
    fn a_list_put_back_from_before_is_not_the_one_at_hand() {
        let dir = due();
        let first = |_: Option<&str>| new(signed(3, "0.8.142"), "\"one\"");
        assert_eq!(
            check(dir.path(), &policy(), NOON, 0, first),
            Checked::Taken(3)
        );
        let old = fs::read(dir.path().join(LIST_FILE_NAME)).unwrap();
        let second = |_: Option<&str>| new(signed(4, "0.8.143"), "\"two\"");
        let next = NOON + DAY;
        assert_eq!(
            check(dir.path(), &policy(), next, 0, second),
            Checked::Taken(4)
        );
        assert_eq!(kept(dir.path(), &policy()).unwrap().sequence, 4);
        fs::write(dir.path().join(LIST_FILE_NAME), old).unwrap();
        assert!(kept(dir.path(), &policy()).is_none());
    }

    #[test]
    fn a_list_from_a_file_is_taken_as_one_from_the_page() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(accept(dir.path(), &policy(), &signed(3, "0.8.142")), Ok(3));
        assert_eq!(kept(dir.path(), &policy()).unwrap().sequence, 3);
        let again = accept(dir.path(), &policy(), &signed(3, "0.8.142")).unwrap_err();
        assert_eq!(again.code(), "list-not-newer");
        let error = accept(dir.path(), &policy(), b"{}").unwrap_err();
        assert_eq!(error.code(), "malformed-envelope");
        assert_eq!(kept(dir.path(), &policy()).unwrap().sequence, 3);
        // The page is asked as after a first start, and not at once.
        let nobody = |_: Option<&str>| -> Result<Again, WebError> { panic!("asked") };
        assert_eq!(
            check(dir.path(), &policy(), NOON, 0, nobody),
            Checked::NotDue
        );
        assert_eq!(kept(dir.path(), &policy()).unwrap().sequence, 3);
    }

    #[test]
    fn a_list_that_is_gone_from_the_disk_comes_again() {
        let dir = due();
        let first = |_: Option<&str>| new(signed(3, "0.8.142"), "\"one\"");
        assert_eq!(
            check(dir.path(), &policy(), NOON, 0, first),
            Checked::Taken(3)
        );
        fs::remove_file(dir.path().join(LIST_FILE_NAME)).unwrap();
        assert!(kept(dir.path(), &policy()).is_none());
        // Asked without the mark of what is gone, and taken under its number.
        let again = |mark: Option<&str>| {
            assert_eq!(mark, None);
            new(signed(3, "0.8.142"), "\"one\"")
        };
        let next = NOON + DAY;
        assert_eq!(
            check(dir.path(), &policy(), next, 0, again),
            Checked::Taken(3)
        );
        assert_eq!(kept(dir.path(), &policy()).unwrap().sequence, 3);
        // An older one still does not come back that way.
        fs::remove_file(dir.path().join(LIST_FILE_NAME)).unwrap();
        let older = |_: Option<&str>| new(signed(2, "0.8.140"), "\"zero\"");
        let checked = check(dir.path(), &policy(), next + DAY, 0, older);
        assert_eq!(checked, Checked::Same);
        assert!(kept(dir.path(), &policy()).is_none());
    }

    /// What a build trusts by itself: the test key in a build for trying
    /// things out, never in one that is given out.
    #[test]
    fn the_test_key_counts_only_in_a_build_for_trying_out() {
        let taken = verify(&signed(3, "0.8.142"), &Policy::for_this_build(), 0);
        if crate::catalog::test_key_trusted() {
            assert_eq!(taken.unwrap().sequence, 3);
        } else {
            assert_eq!(taken.unwrap_err().code(), "test-key-rejected");
        }
    }

    #[test]
    fn the_list_is_asked_for_at_our_own_page_only() {
        assert!(LIST_ADDRESS.starts_with(PAGE));
        assert_eq!(web::host(LIST_ADDRESS), "playdeck16.github.io");
    }

    /// Asks Deck16's own page three times, so it only runs on request:
    /// `cargo test -p deck16-core the_page_does_not_send -- --ignored --nocapture`.
    /// While that page is not there yet, `DECK16_PROBE_PAGE` names another
    /// one of the same host to try the question with.
    #[test]
    #[ignore = "asks Deck16's page over the network"]
    fn the_page_does_not_send_again_what_has_not_changed() {
        let page = std::env::var("DECK16_PROBE_PAGE").unwrap_or_else(|_| PAGE.to_owned());
        let first = web::fetch_again(&page, None, 1 << 20).unwrap();
        let Again::New {
            bytes,
            mark: Some(mark),
        } = first
        else {
            panic!("the page gave no mark: {first:?}");
        };
        println!("the page: {} bytes, mark {mark}", bytes.len());
        let again = web::fetch_again(&page, Some(&mark), 1 << 20).unwrap();
        assert_eq!(again, Again::Same);
        match web::fetch_again(LIST_ADDRESS, None, MAX_LIST_BYTES as u64) {
            Ok(Again::New { bytes, mark }) => println!("a list: {} bytes, {mark:?}", bytes.len()),
            other => println!("no list: {other:?}"),
        }
    }

    fn with_catalog(sequence: u64, catalog: serde_json::Value) -> Vec<u8> {
        let mut document = document(sequence, "0.8.142");
        document["catalog"] = catalog;
        signed_as(CONTENT_TYPE_VERSIONS, &document)
    }

    #[test]
    fn a_catalog_is_fetched_from_our_own_page_only() {
        let at = |url: &str| {
            let bytes = with_catalog(3, json!({ "sequence": 9, "url": url }));
            verify(&bytes, &policy(), 0).unwrap().catalog()
        };
        let good = "https://playdeck16.github.io/catalog/catalog-0009.signed.json";
        assert_eq!(at(good).unwrap().sequence, 9);
        for url in [
            "https://elsewhere.example/catalog.signed.json",
            "http://playdeck16.github.io/catalog.signed.json",
            "https://playdeck16.github.io.elsewhere.example/catalog.signed.json",
            "https://playdeck16.github.io/../other/catalog.signed.json",
            "https://playdeck16.github.io/catalog.signed.json?who=me",
            "https://playdeck16.github.io/@elsewhere.example/c.json",
            "https://playdeck16.github.io/",
        ] {
            assert_eq!(at(url), None, "{url}");
        }
        let bytes = with_catalog(3, json!("soon"));
        assert_eq!(verify(&bytes, &policy(), 0).unwrap().catalog(), None);
    }

    #[test]
    fn the_catalog_the_list_points_to_is_fetched_once_and_accepted_as_any_other() {
        let example = include_bytes!("../../../testdata/catalog/catalog.test-signed.json");
        let build = Policy::for_this_build();
        let (payload, _) = open_envelope(
            example,
            CONTENT_TYPE_CATALOG,
            &policy().trusted_keys,
            1 << 23,
        )
        .unwrap();
        let number = serde_json::from_slice::<Header>(&payload).unwrap().sequence;
        let nobody = |_: &str| -> Result<Vec<u8>, WebError> { panic!("asked") };

        let dir = due();
        // No list, no catalog.
        assert_eq!(newer_catalog(dir.path(), &policy(), nobody), None);
        let address = "https://playdeck16.github.io/catalog.signed.json";
        let list = with_catalog(3, json!({ "sequence": number, "url": address }));
        let taken = |_: Option<&str>| new(list.clone(), "\"one\"");
        assert_eq!(
            check(dir.path(), &policy(), NOON, 0, taken),
            Checked::Taken(3)
        );

        // The page does not have it: nothing changes, and the day is over.
        let gone = |_: &str| {
            Err(WebError::Status {
                host: "playdeck16.github.io".to_owned(),
                status: 404,
            })
        };
        let checked = newer_catalog(dir.path(), &policy(), gone);
        assert!(
            matches!(checked, Some(CatalogChecked::Refused(_))),
            "{checked:?}"
        );
        // Something else lies there.
        let other = |_: &str| Ok(list.clone());
        let checked = newer_catalog(dir.path(), &policy(), other);
        assert!(
            matches!(checked, Some(CatalogChecked::Refused(_))),
            "{checked:?}"
        );
        let store = CatalogStore::new(dir.path());
        assert!(!store.stored_file().exists());

        let asked = Cell::new(0);
        let fetch = |from: &str| {
            asked.set(asked.get() + 1);
            assert_eq!(from, address);
            Ok(example.to_vec())
        };
        let checked = newer_catalog(dir.path(), &policy(), fetch);
        if crate::catalog::test_key_trusted() {
            assert_eq!(checked, Some(CatalogChecked::Taken(number)));
            assert_eq!(fs::read(store.stored_file()).unwrap(), example);
            // It is at hand now, and nobody is asked for it again.
            assert_eq!(newer_catalog(dir.path(), &policy(), nobody), None);
        } else {
            // A build that is given out does not take the test key.
            assert!(
                matches!(checked, Some(CatalogChecked::Refused(_))),
                "{checked:?}"
            );
            assert!(!store.stored_file().exists());
        }
        assert_eq!(asked.get(), 1);
        // And a build that does not trust who signed the list asks nobody.
        if !crate::catalog::test_key_trusted() {
            assert_eq!(newer_catalog(dir.path(), &build, nobody), None);
        }
    }

    #[test]
    fn who_turned_the_daily_look_off_is_asked_nothing() {
        use crate::settings::{set, settings_file, KEY_DAILY_VERSIONS};
        let nobody = |_: Option<&str>| -> Result<Again, WebError> { panic!("asked") };
        let none = |_: &str| -> Result<Vec<u8>, WebError> { panic!("fetched") };
        let asked = Cell::new(0);
        let same = |_: Option<&str>| {
            asked.set(asked.get() + 1);
            Ok(Again::Same)
        };

        let dir = due();
        set(dir.path(), KEY_DAILY_VERSIONS, Some("off")).unwrap();
        let before = fs::read(dir.path().join(STATE_FILE_NAME)).unwrap();
        for days in 0..3 {
            let now = NOON + days * DAY;
            assert_eq!(look(dir.path(), &policy(), now, 7, nobody, none), None);
        }
        // Nothing was written down either.
        assert_eq!(fs::read(dir.path().join(STATE_FILE_NAME)).unwrap(), before);

        // Turned on again, the page is asked at once, the day being over.
        set(dir.path(), KEY_DAILY_VERSIONS, Some("on")).unwrap();
        let looked = look(dir.path(), &policy(), NOON, 7, same, none);
        assert_eq!(looked, Some((Checked::Same, None)));
        assert_eq!(
            look(dir.path(), &policy(), NOON + 60, 7, nobody, none),
            None
        );
        assert_eq!(asked.get(), 1);

        // And where nobody can read what was chosen, nobody is asked.
        fs::write(settings_file(dir.path()), "{ no settings").unwrap();
        let later = NOON + 3 * DAY;
        assert_eq!(look(dir.path(), &policy(), later, 7, nobody, none), None);
    }

    #[test]
    fn a_newer_deck16_is_known_from_the_list_and_only_a_newer_one() {
        let with = |app: serde_json::Value| -> List {
            let mut document = document(3, "0.8.142");
            document["deck16"] = app;
            verify(&signed_as(CONTENT_TYPE_VERSIONS, &document), &policy(), 0).unwrap()
        };
        let this = semver::Version::new(0, 4, 2);
        let newer = |version: &str| with(json!({ "version": version })).newer_than(&this);
        assert_eq!(newer("0.5.0"), Some(semver::Version::new(0, 5, 0)));
        assert_eq!(newer("1.0.0"), Some(semver::Version::new(1, 0, 0)));
        assert_eq!(newer("0.4.2"), None);
        assert_eq!(newer("0.4.1"), None);
        // What is no version says nothing, and neither does a list without.
        assert_eq!(newer("soon"), None);
        assert_eq!(newer("https://elsewhere.example/Deck16.dmg"), None);
        assert_eq!(with(json!("0.5.0")).newer_than(&this), None);
        let plain = verify(&signed(3, "0.8.142"), &policy(), 0).unwrap();
        assert_eq!(plain.newer_than(&this), None);
        // A list says more than this program reads: where to get it is not
        // taken from there.
        let more = with(json!({ "version": "0.5.0", "url": "https://elsewhere.example/" }));
        assert_eq!(more.newer_than(&this), Some(semver::Version::new(0, 5, 0)));
    }

    #[test]
    fn the_signer_hears_what_no_program_could_use() {
        let known = |id: &str| id == "xemu";
        let read = |document: &serde_json::Value| -> List {
            verify(&signed_as(CONTENT_TYPE_VERSIONS, document), &policy(), 0).unwrap()
        };
        assert_eq!(
            read(&document(3, "0.8.142")).problems(&known),
            Vec::<String>::new()
        );
        let mut newest = document(3, "0.8.142");
        newest["deck16"] = json!({ "version": "0.5.0" });
        assert_eq!(read(&newest).problems(&known), Vec::<String>::new());
        let wrong: [&dyn Fn(&mut serde_json::Value); 8] = [
            &|it| it["deck16"] = json!({ "version": "the next one" }),
            &|it| it["emulators"][0]["id"] = json!("xemuu"),
            &|it| it["emulators"][0]["to_app"] = json!("soon"),
            &|it| it["emulators"][0]["to_app"] = json!(null),
            &|it| it["emulators"][0]["builds"][0]["sha256"] = json!("7c0b"),
            &|it| it["emulators"][0]["version"] = json!("0.8.143"),
            &|it| it["catalog"] = json!({ "sequence": 4, "url": "https://elsewhere.example/c" }),
            &|it| {
                let again = it["emulators"][0].clone();
                it["emulators"].as_array_mut().unwrap().push(again);
            },
        ];
        for (number, change) in wrong.iter().enumerate() {
            let mut document = document(3, "0.8.142");
            change(&mut document);
            assert_eq!(read(&document).problems(&known).len(), 1, "change {number}");
        }
    }
}
