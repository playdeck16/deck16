// SPDX-License-Identifier: GPL-3.0-only

//! Titles for a console that fans have made into a program for Windows.
//!
//! Such a port brings no game with it. It is built on the user's machine
//! from the user's own disc: its setup copies the files of the disc, turns
//! the program of the console into C and compiles that, with a Python and a
//! compiler that come in its own release. Deck16 fetches that release from
//! where its makers put it, with the size and checksum fixed here, and lets
//! the setup of the port do the rest. On a Mac all of it runs in Wine, in a
//! Windows folder of its own; on Windows as it is.

use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::picture::Picture;
use crate::extract::{extract_archive_watched, ExtractLimits};
use crate::install::common::{fetch, write_error, Scratch, Turn};
use crate::install::{Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};
use crate::play::{launch, Place, PlayError};
use crate::screen::{value_of, with_value, Screen};

/// In Deck16's data directory.
pub const DIR_NAME: &str = "ports";
/// Written when a port is built and can be played.
pub(super) const READY: &str = "deck16-ready";
/// Beside it: building the port again, with more of Deck16's changes, went
/// wrong here, and the build before stays in use. Says for which state.
const KEPT: &str = "deck16-kept";
/// Beside the program while it is built again: the program as it was.
const BEFORE: &str = "before";
/// Beside the mark of a finished release: the user went back from it to the
/// older build. Says from which release, so that the next one is played by
/// itself again.
const WENT_BACK: &str = "deck16-went-back";
/// In the port's folder: for which state of the port the code lying there
/// was unpacked.
const CODE_OF: &str = "deck16-code";
/// In a toolkit: the release's own patches are laid in it.
const OWN_PATCHES_LAID: &str = "deck16-patches-laid";
/// The little program of ours that has the setup of the port do its work
/// and tells Deck16 how far it is.
const DRIVER: &str = "deck16_setup.py";

/// The older build that stayed when a newer release came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Former {
    /// Its version, without the changes Deck16 made to it.
    pub version: String,
    /// The newer release beside it.
    pub newer: &'static str,
    /// The older one is played.
    pub used: bool,
}

/// A port, as one of its releases has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    /// The page of the title.
    pub title: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub licence: &'static str,
    /// The release: size, SHA-256 and address.
    pub(super) file: (u64, &'static str, &'static str),
    /// The folder the archive has everything in.
    pub(super) top: &'static str,
    /// In that folder, what its setup and the game take as their root.
    root: &'static str,
    /// In the root, the Python that builds it.
    python: &'static str,
    /// In the root, the program that is built.
    program: &'static str,
    /// How it is built.
    build: Build,
    /// In the root, what only the build needs: its Python, the compiler
    /// and the code. Taken away once the game is built.
    only_for_building: &'static [&'static str],
    /// What the disc, the release and the build take on the disk.
    space: u64,
    /// Asked of the game with every start, as its own launcher does.
    switches: &'static [(&'static str, &'static str)],
    /// Only under Wine: Wine keeps memory apart in a way the game has to be
    /// told of, and the game hangs when it waits for its own turns there.
    in_wine: &'static [(&'static str, &'static str)],
    /// Changes to its code before it is built, as unified diffs, with the
    /// file in the root each is for.
    patches: &'static [(&'static str, &'static str)],
    /// Brought by the user and not tried by Deck16, see [`super::trial`].
    tried: bool,
}

/// How a port is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Build {
    /// The release brings a Python, a compiler and a setup of its own: in
    /// the root, the module with `run_setup`.
    OwnSetup { setup: &'static str },
    /// The release is code only. Its toolkit comes from a fixed commit, the
    /// Python and the compiler from the release of another port, and a
    /// builder of Deck16's own does what its setup does on Windows.
    FromCode {
        /// The toolkit: size, SHA-256 and address, the folder the archive
        /// has it in, and where in the root it goes.
        toolkit: (
            (u64, &'static str, &'static str),
            &'static str,
            &'static str,
        ),
        /// The port whose release brings the Python and the compiler.
        tools_from: &'static str,
        /// In the root, the release's own changes to the toolkit.
        own_patches: &'static str,
        /// The builder, run with the disc.
        builder: &'static str,
    },
    /// The release brings the program, and nothing is built. An older release
    /// that was built stays beside it.
    Finished,
}

/// Unreal Championship 2 since its port was made anew: the program comes
/// ready to run and reads the disc image itself. For Windows; under Wine on a
/// Mac the release before was measured and stays.
///
/// When a release after this one takes its place, this one has to become part
/// of [`Port::beside`] first: whoever has only this one would otherwise have
/// nothing to play until the new one is fetched, and no way back.
static FINISHED_UC2: Port = Port {
    title: "uc2",
    name: "uc2-recomp",
    version: "0.6.0",
    licence: "MIT",
    file: (
        8_647_916,
        "3af1ea2327827e6abe521bd47ccdc4a8b56e1c203e5f55f4a08b04729fec6a35",
        "https://github.com/ClydeyEXE/uc2-recomp/releases/download/v0.6.0/UC2Recomp-v0.6.0-Windows-x64.zip",
    ),
    top: ".",
    root: "0.6.0",
    python: "",
    program: "ucc2_recomp.exe",
    build: Build::Finished,
    only_for_building: &[],
    space: 512 * 1024 * 1024,
    switches: &[],
    in_wine: &[],
    patches: &[],
    tried: false,
};

/// A game is being played, and gets the whole computer: a build that runs
/// meanwhile makes hardly any headway. Windows can do that to programs, and
/// a Mac leaves them what its slower cores have to spare.
static AT_PLAY: AtomicBool = AtomicBool::new(false);

/// Says whether a game is being played now.
pub fn at_play(on: bool) {
    AT_PLAY.store(on, Ordering::Relaxed);
}

/// Deck16 is being closed, see [`Port::end_builds`].
static ENDING: AtomicBool = AtomicBool::new(false);

/// Lets a port show a picture without waiting for the screen. The port keeps
/// its own pace, 60 pictures a second; waiting for the screen on top of that,
/// DXVK let every second picture go: the port counted 60 and 30 were shown.
/// The newest finished picture is shown whole, so nothing is torn.
#[cfg(target_os = "linux")]
pub(super) fn unheld(command: &mut Command) {
    command
        .env("RECOMP_PRESENT_VSYNC", "0")
        .env("DXVK_CONFIG", "dxgi.tearFree = True");
}

/// Every port Deck16 knows.
pub static PORTS: &[Port] = &[Port {
    title: "uc",
    name: "UnrealChampionshipPC",
    version: "1.0.4",
    licence: "MIT",
    file: (
        99_957_087,
        "4797f5dfec8ea661d10b9d7bf938408f8b52959cc8966f724fdb6ebe33b156bb",
        "https://github.com/Grabisoft/UnrealChampionshipPC/releases/download/v1.0.4/UnrealChampionshipPC-1.0.4.zip",
    ),
    top: "UnrealChampionshipPC-1.0.4",
    root: "files",
    python: "runtime/python/python.exe",
    program: "build/game/uc_recomp.exe",
    build: Build::OwnSetup {
        setup: "tools/launcher",
    },
    only_for_building: &["runtime", "src", "tools", "scripts"],
    space: 5 * 1024 * 1024 * 1024,
    switches: &[
        // The port's own search for the causes of slow pictures. It stops the
        // game again and again to look, which makes a slow picture slower.
        ("RECOMP_HITCH_SAMPLER", "0"),
        ("RECOMP_EXT_VMA", "1"),
        ("RECOMP_AC97_READY", "1"),
        ("RECOMP_PB_EXEC", "1"),
        ("RECOMP_VBLANK", "paced"),
        ("RECOMP_PB_WALK", "dma"),
        ("RECOMP_GUEST_CPUS", "2"),
        ("RECOMP_HEAP_RECLAIM", "1"),
        // As on the Xbox, only one part of the game at a time may set up the
        // sound chip. Without this two of them mix up each other's voices: one
        // plays at full volume, another whatever lies in memory.
        ("RECOMP_DISPATCH_GATE", "1"),
        ("RECOMP_FB_WINDOW", "1"),
        ("RECOMP_USB", "1"),
        ("RECOMP_KEYBOARD", "1"),
        ("RECOMP_D3D_PRESENT", "1"),
        ("RECOMP_PRESENT_VSYNC", "1"),
        ("RECOMP_SKIP_INTRO", "1"),
        ("RECOMP_MKB", "1"),
        // The keys of its launcher's defaults: weapons 1 to 0, E, G, Tab,
        // Q, T and the wheel.
        (
            "RECOMP_UC_KEYS",
            "0x31,0x32,0x33,0x34,0x35,0x36,0x37,0x38,0x39,0x30,wheel,0x45,0x47,0x9,0x51,0x54",
        ),
        ("RECOMP_MKB_DZ", "0.42"),
        ("RECOMP_UC_MOUSE_SENS", "1.00"),
        ("RECOMP_UC_MOUSE_INVERT", "0"),
        ("RECOMP_PS_PADS", "1"),
        ("RECOMP_WINDOW_SCALE", "2"),
        ("RECOMP_CRT", "off"),
        ("RECOMP_NET", "0"),
        ("RECOMP_APU_MIXDOWN_ALL", "1"),
    ],
    // Wine on a Mac counts two pixels for every point: three times the
    // Xbox's picture is a window 720 points high, as high as the window of
    // the other console games. It is 1280 wide, or 960 when 4:3 is chosen.
    in_wine: &[
        ("RECOMP_WIN_PLACEHOLDER", "1"),
        ("RECOMP_WINDOW_SCALE", "3"),
    ],
    // The port's hitch sampler stops the game's main thread now and then;
    // under Wine on a Mac such a thread can end silently and the game
    // stands still. Found and measured with Unreal Championship 2, whose
    // port has the same code.
    //
    // The port keeps the console's memory in two stores that share their
    // page numbers, and its sound chip, which is handed a number, read the
    // sound effects of a map where the music lay: a crackle from a match's
    // start, or from the minute a later effect was loaded. In a recording
    // of what the music's voice read, 30541 of 119480 blocks were no music;
    // with the two stores kept out of each other's numbers, 0 of 119580.
    //
    // And the port put the pointer back into the middle at every poll,
    // which under Wine throws away the movement not yet passed on: of the
    // counts a mouse sent, 13 to 82 in a hundred arrived, by its pace. Held
    // there by an area of one point, all of them arrive.
    //
    // In widescreen the port keeps the shape of the HUD and the menus by
    // squeezing them toward the middle, but only on one of its two ways of
    // drawing, and they took the other: the crosshair was 84 points wide
    // and 62 high. Sent the first way it is 62 by 62.
    patches: &[
        (
            "src/gpu_d3d11.c",
            include_str!("patches/hitch-sampler-off-under-wine.patch"),
        ),
        (
            "tools/xboxrecomp/src/kernel/xbox_memory_layout.c",
            include_str!("patches/uc-one-page-number-one-owner.patch"),
        ),
        (
            "tools/xboxrecomp/src/input/mkb_input.c",
            include_str!("patches/uc-pointer-held-by-its-area.patch"),
        ),
        (
            "src/gpu_d3d11.c",
            include_str!("patches/uc-wide-hud-keeps-its-shape.patch"),
        ),
        // As in the second port, where it was found and measured: the game
        // sets its voices in the sound chip's registers, and every access
        // was a fault to catch and decode. The driver hands those accesses
        // to the model of the chip directly; these are the functions it
        // calls.
        (
            "tools/xboxrecomp/src/apu/apu_mmio_hook.c",
            include_str!("patches/sound-registers-without-a-fault.patch"),
        ),
    ],
    tried: false,
},
Port {
    title: "uc2",
    name: "uc2-recomp",
    version: "0.4.0",
    licence: "MIT",
    file: (
        253_441,
        "34a020677a668a9b8755af46006daa7e5e3eee2c94919a87f6cfd9409245bed1",
        "https://github.com/ClydeyEXE/uc2-recomp/archive/refs/tags/v0.4.0.zip",
    ),
    top: "uc2-recomp-0.4.0",
    root: ".",
    python: "runtime/python/python.exe",
    program: "build/game/ucc2_recomp.exe",
    build: Build::FromCode {
        // The commit the release names (tools/setup.ps1), MIT.
        toolkit: (
            (
                2_381_027,
                "ea40ee3402f55fbe344fb804736e97986dbf1399d1043770fb39ab87543ede33",
                "https://github.com/sp00nznet/xboxrecomp/archive/343b6d8901723b37ce568b2418c5df4e1fe1d223.zip",
            ),
            "xboxrecomp-343b6d8901723b37ce568b2418c5df4e1fe1d223",
            "third_party/xboxrecomp",
        ),
        tools_from: "uc",
        own_patches: "patches",
        builder: include_str!("port_drivers/uc2.py"),
    },
    only_for_building: &[
        "runtime",
        "src",
        "third_party",
        "tools",
        "patches",
        "build/game/obj",
    ],
    space: 5 * 1024 * 1024 * 1024,
    // As its own Play.cmd, and the mouse and the keyboard as a pad.
    switches: &[
        // The port's own search for the causes of slow pictures. It stops the
        // game again and again to look, which makes a slow picture slower.
        ("RECOMP_HITCH_SAMPLER", "0"),
        ("RECOMP_EXT_VMA", "1"),
        ("RECOMP_AC97_READY", "1"),
        ("RECOMP_PB_EXEC", "1"),
        ("RECOMP_VBLANK", "paced"),
        ("RECOMP_PB_WALK", "dma"),
        ("RECOMP_GUEST_CPUS", "2"),
        ("RECOMP_HEAP_RECLAIM", "1"),
        ("RECOMP_DISPATCH_GATE", "1"),
        ("RECOMP_FB_WINDOW", "1"),
        ("RECOMP_USB", "1"),
        ("RECOMP_KEYBOARD", "1"),
        ("RECOMP_D3D_PRESENT", "1"),
        ("RECOMP_PRESENT_VSYNC", "1"),
        ("RECOMP_MKB", "1"),
        // The title's own dead zone: with less, a slow hand turns nothing.
        ("RECOMP_MKB_DZ", "0.42"),
    ],
    // Wine on a Mac counts two pixels for every point: three times the
    // Xbox's picture is a window 720 points high, as high as the window of
    // the other console games. It is 1280 wide, or 960 when 4:3 is chosen.
    in_wine: &[
        ("RECOMP_WIN_PLACEHOLDER", "1"),
        ("RECOMP_WINDOW_SCALE", "3"),
    ],
    // The same hitch sampler as in the first one; here it was found. Then
    // 1080 lines until the owner chooses otherwise in the port's panel, and
    // the mouse as a steady speed of the stick, with a click that is not lost.
    //
    // Release 0.3.0 stood at 30 to 45 pictures a second in a match on an
    // Apple-Silicon Mac, and Deck16 changed seven more places of its code for
    // that. Release 0.4.0 does the same work in its own way: in a match of 25
    // minutes against seven bots it showed 59.2 to 60.0 where 0.3.0 with
    // those changes showed 57.4 to 58.3, on half the processor, and it keeps
    // the programs it has made for the graphics card for the next start.
    patches: &[
        (
            "src/gpu_d3d11.c",
            include_str!("patches/hitch-sampler-off-under-wine.patch"),
        ),
        (
            "src/gpu_d3d11.c",
            include_str!("patches/uc2-render-1080-lines.patch"),
        ),
        (
            "third_party/xboxrecomp/src/input/mkb_input.c",
            include_str!("patches/uc2-mouse-and-keys.patch"),
        ),
        // As in the first port: held in the whole window, the pointer tells
        // the game where it is instead of how far the mouse went, and the
        // port drops that.
        (
            "third_party/xboxrecomp/src/input/mkb_input.c",
            include_str!("patches/uc2-pointer-held-by-its-area.patch"),
        ),
        // The game sets its voices in the sound chip's registers some 27,000
        // times a second in a fight, and every access was a fault to catch
        // and decode, a third of its main thread. The driver hands those
        // accesses to the model of the chip directly; these are the
        // functions it calls.
        (
            "third_party/xboxrecomp/src/apu/apu_mmio_hook.c",
            include_str!("patches/sound-registers-without-a-fault.patch"),
        ),
    ],
    tried: false,
}];

impl Port {
    /// The port of a title, where one runs on this system.
    pub fn for_title(title: &str) -> Option<&'static Port> {
        Self::known(title).filter(|_| here())
    }

    /// The port of a title, wherever it runs.
    pub(crate) fn known(title: &str) -> Option<&'static Port> {
        let newest = std::iter::once(Self::newest_of_uc2())
            .filter(|_| cfg!(any(windows, target_os = "linux")));
        newest.chain(PORTS).find(|port| port.title == title)
    }

    /// The release of a title that Deck16 knows and has tried here.
    pub(super) fn tested(title: &str) -> &'static Port {
        Self::known(title).unwrap_or(&FINISHED_UC2)
    }

    /// What the makers release of a title now, by which a newer one is known:
    /// the second port comes finished since 0.5.
    pub(super) fn released(title: &str) -> &'static Port {
        match title {
            "uc2" => &FINISHED_UC2,
            _ => Self::tested(title),
        }
    }

    /// The files by which a release of it is known, from its top folder.
    pub(super) fn marks(&self) -> Vec<String> {
        match self.build {
            Build::OwnSetup { setup } => vec![
                format!("{}/{}", self.root, self.python),
                format!("{}/{setup}/uc_launcher.py", self.root),
            ],
            _ => vec![self.program.to_owned()],
        }
    }

    /// What a brought release of it takes on the disk.
    pub(crate) fn tried_space(title: &str) -> u64 {
        Self::released(title).space
    }

    /// Another release of the same port, as its makers made it. On a Mac with
    /// those of Deck16's changes that still find their place: what makes a
    /// port run well in Wine its makers do not see.
    pub(super) fn as_tried(&self, version: &'static str) -> Port {
        Port {
            version,
            root: if self.is_finished() {
                "game"
            } else {
                self.root
            },
            patches: if crate::wine::HERE { self.patches } else { &[] },
            tried: true,
            ..*self
        }
    }

    /// Puts an unpacked release where this port has its own.
    pub(super) fn lay_tried(&self, content: &Path, data_dir: &Path) -> io::Result<()> {
        if self.is_finished() {
            return crate::patient::rename_unpacked(content, self.root(data_dir));
        }
        for entry in fs::read_dir(content)? {
            let entry = entry?;
            let to = self.folder(data_dir).join(entry.file_name());
            crate::patient::rename_unpacked(entry.path(), to)?;
        }
        fs::write(self.root(data_dir).join(CODE_OF), self.made())
    }

    /// The release the user brought, where that is set up and wanted.
    fn brought(&self, data_dir: &Path) -> Option<&'static Port> {
        if self.tried {
            return None;
        }
        super::trial::wanted(self.title, data_dir).filter(|port| port.is_ready(data_dir))
    }

    /// Whether it was brought by the user.
    pub(super) fn is_tried(&self) -> bool {
        self.tried
    }

    /// As if it had been set up.
    #[cfg(test)]
    pub(super) fn say_ready(&self, data_dir: &Path) {
        let (folder, says) = match self.is_finished() {
            true => (self.root(data_dir), self.version.to_owned()),
            false => (self.folder(data_dir), self.made()),
        };
        fs::write(folder.join(READY), says).unwrap();
    }

    /// The one that is built on this computer.
    #[cfg(test)]
    pub(super) fn built_here(title: &str) -> &'static Port {
        PORTS.iter().find(|port| port.title == title).unwrap()
    }

    pub(crate) fn newest_of_uc2() -> &'static Port {
        &FINISHED_UC2
    }

    /// Its program comes ready to run.
    pub fn is_finished(&self) -> bool {
        matches!(self.build, Build::Finished)
    }

    /// The build of an older release, where that is what there is to play.
    fn older(&self, data_dir: &Path) -> Option<&'static Port> {
        if self.is_ready(data_dir) && !self.went_back(data_dir) {
            return None;
        }
        self.beside(data_dir)
    }

    /// The build of an older release that is there, played or not.
    fn beside(&self, data_dir: &Path) -> Option<&'static Port> {
        if self.tried || !self.is_finished() {
            return None;
        }
        let mut built = PORTS.iter().filter(|port| port.title == self.title);
        built.find(|port| port.is_playable(data_dir))
    }

    fn went_back(&self, data_dir: &Path) -> bool {
        let mark = self.root(data_dir).join(WENT_BACK);
        fs::read_to_string(mark).is_ok_and(|from| from == self.version)
    }

    /// The older build beside this release, for whoever wants it back.
    /// `None` as well while another release is played that the user brought:
    /// from that one the way back leads here first.
    pub fn former(&self, data_dir: &Path) -> Option<Former> {
        if !self.is_ready(data_dir) || self.brought(data_dir).is_some() {
            return None;
        }
        let built = self.beside(data_dir)?.built(data_dir)?;
        let version = built.split_whitespace().next()?.to_owned();
        Some(Former {
            version,
            newer: self.version,
            used: self.went_back(data_dir),
        })
    }

    /// Plays the older build from now on, or the newer release again. Nothing
    /// is taken away.
    pub fn choose_former(&self, data_dir: &Path, former: bool) -> io::Result<()> {
        let mark = self.root(data_dir).join(WENT_BACK);
        if former {
            if self.former(data_dir).is_none() {
                return Err(io::ErrorKind::NotFound.into());
            }
            return fs::write(mark, self.version);
        }
        match fs::remove_file(mark) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// What is played is a build of an older release, with the panel, the
    /// keys and the settings of that one.
    pub fn plays_older(&self, data_dir: &Path) -> bool {
        self.brought(data_dir).is_none() && self.older(data_dir).is_some()
    }

    /// The release the user wants comes ready to run, whether it is set up
    /// yet or not.
    pub fn comes_finished(&self, data_dir: &Path) -> bool {
        super::trial::wanted(self.title, data_dir)
            .unwrap_or(self)
            .is_finished()
    }

    /// What is played came ready to run, with the menu, the keys and the
    /// settings of such a release.
    pub fn plays_finished(&self, data_dir: &Path) -> bool {
        match self.brought(data_dir) {
            Some(brought) => brought.is_finished(),
            None => self.is_finished() && self.older(data_dir).is_none(),
        }
    }

    /// Where what came off the disc lies.
    pub(super) fn assets(&self, data_dir: &Path) -> PathBuf {
        if self.is_finished() {
            self.folder(data_dir).join("assets")
        } else {
            self.root(data_dir).join("assets")
        }
    }

    /// Everything it fetches of its own, the release first.
    pub(crate) fn files(&self) -> Vec<(u64, &'static str, &'static str)> {
        match self.build {
            Build::OwnSetup { .. } | Build::Finished => vec![self.file],
            Build::FromCode { toolkit, .. } => vec![self.file, toolkit.0],
        }
    }

    /// What in the root shows that the release is there.
    fn release_mark(&self) -> &'static str {
        match self.build {
            Build::OwnSetup { .. } => self.python,
            Build::Finished => self.program,
            Build::FromCode { .. } => "CMakeLists.txt",
        }
    }

    pub(crate) fn space(&self) -> u64 {
        self.space
    }

    /// Everything of the port.
    pub fn folder(&self, data_dir: &Path) -> PathBuf {
        if self.tried {
            return folder(&super::trial::dir_name(self.title), data_dir);
        }
        folder(self.title, data_dir)
    }

    pub(super) fn root(&self, data_dir: &Path) -> PathBuf {
        self.folder(data_dir).join(self.root)
    }

    pub(super) fn program(&self, data_dir: &Path) -> PathBuf {
        in_folder(&self.root(data_dir), self.program)
    }

    /// Built from the user's disc and ready to play.
    pub fn is_ready(&self, data_dir: &Path) -> bool {
        if self.is_finished() {
            let mark = self.root(data_dir).join(READY);
            return fs::read_to_string(mark).is_ok_and(|made| made == self.version)
                && self.program(data_dir).is_file();
        }
        let folder = self.folder(data_dir);
        let says = |mark: &str| {
            fs::read_to_string(folder.join(mark)).is_ok_and(|made| made == self.made())
        };
        (says(READY) || folder.join(READY).is_file() && says(KEPT))
            && self.program(data_dir).is_file()
    }

    /// There is a build of it, made before Deck16 changed more of its code:
    /// setting it up builds it once more.
    pub fn is_older(&self, data_dir: &Path) -> bool {
        if self.brought(data_dir).is_some() {
            return false;
        }
        if self.is_finished() {
            return !self.is_ready(data_dir) && self.older(data_dir).is_some();
        }
        self.folder(data_dir).join(READY).is_file()
            && self.program(data_dir).is_file()
            && !self.is_ready(data_dir)
    }

    /// What the build that is there says of itself: the version it was made
    /// from and how many of Deck16's changes are in it. The one of this
    /// Deck16, or an older one that is still played.
    pub fn built(&self, data_dir: &Path) -> Option<String> {
        if let Some(other) = self.brought(data_dir).or_else(|| self.older(data_dir)) {
            return other.built(data_dir);
        }
        let mark = if self.is_finished() {
            self.root(data_dir)
        } else {
            self.folder(data_dir)
        };
        fs::read_to_string(mark.join(READY))
            .ok()
            .filter(|made| !made.trim().is_empty())
    }

    /// There is a build to play: the one of this Deck16, or one from before
    /// it changed more of the port's code. A game that ran yesterday runs
    /// today, and nobody has to wait for a build to play it.
    pub fn is_playable(&self, data_dir: &Path) -> bool {
        if self.brought(data_dir).is_some() {
            return true;
        }
        if self.is_finished() {
            return self.is_ready(data_dir) || self.older(data_dir).is_some();
        }
        let program = self.program(data_dir);
        self.folder(data_dir).join(READY).is_file()
            && (program.is_file() || program.with_extension(BEFORE).is_file())
    }

    /// What only one does at a time: building it.
    fn turn(&self) -> String {
        if self.tried {
            return super::trial::dir_name(self.title);
        }
        format!("port-{}", self.title)
    }

    /// It is being built right now, and its program with it.
    fn is_building(&self) -> bool {
        Turn::taken(&self.turn())
    }

    /// That, or another release of the same game.
    fn is_any_building(&self) -> bool {
        self.is_building() || Turn::taken(&super::trial::dir_name(self.title))
    }

    /// Ends every build under way, before Deck16 itself ends: what builds is
    /// no part of it and would go on alone, for half an hour with all the
    /// processor has. The parts that are done stay done, and to whoever waits
    /// for the build it was cancelled: it did not fail.
    pub fn end_builds() {
        ENDING.store(true, Ordering::Relaxed);
        for port in PORTS.iter().filter(|port| port.is_any_building()) {
            crate::wine::end_all(port.title);
        }
    }

    /// Puts the program back as it was before a build that never came to an
    /// end, because Deck16 was closed in the middle of it. Only for whoever
    /// knows that no build is underway.
    fn bring_back(&self, data_dir: &Path) {
        let program = self.program(data_dir);
        let before = program.with_extension(BEFORE);
        if !before.is_file() {
            return;
        }
        let made = fs::read_to_string(self.folder(data_dir).join(READY));
        if program.is_file() && made.is_ok_and(|made| made == self.made()) {
            // The build did come to its end: only the copy was left lying.
            let _ = fs::remove_file(&before);
        } else {
            let _ = crate::patient::rename(&before, &program);
        }
    }

    /// The build in use is an older one, because the newer one could not be
    /// made here.
    pub fn is_kept(&self, data_dir: &Path) -> bool {
        let folder = self.folder(data_dir);
        self.brought(data_dir).is_none()
            && fs::read_to_string(folder.join(KEPT)).is_ok_and(|made| made == self.made())
            && !fs::read_to_string(folder.join(READY)).is_ok_and(|made| made == self.made())
    }

    /// Where the game is once it was built, with what came off the disc: for
    /// its music, which a build of an older version has too.
    pub fn place(&self, data_dir: &Path) -> Option<Place> {
        if let Some(other) = self.brought(data_dir).or_else(|| self.older(data_dir)) {
            return other.place(data_dir);
        }
        let root = self.root(data_dir);
        let assets = self.assets(data_dir);
        let built = if self.is_finished() {
            self.is_ready(data_dir)
        } else {
            self.folder(data_dir).join(READY).is_file()
        };
        (built && assets.is_dir()).then(|| Place {
            executable: self.program(data_dir),
            install_dir: root,
            data_dir: assets,
            settings: None,
        })
    }

    /// What the ready mark says: the version, and how many changes Deck16
    /// made to it. A build with fewer is built again.
    ///
    /// One the user brought is what it was when it was built: its code cannot
    /// be fetched again, so another number of changes is no reason to.
    fn made(&self) -> String {
        match self.patches.len() {
            _ if self.tried => self.version.to_owned(),
            0 => self.version.to_owned(),
            changes => format!("{} with {changes} changes", self.version),
        }
    }

    /// Fetches the port and builds the game from the user's disc. Takes
    /// half an hour and more; every part that is done stays done.
    ///
    /// A port that was built before, with fewer of Deck16's changes, is built
    /// again. Its program is kept aside meanwhile: when the new build fails,
    /// the old program is back and stays the one that is played, until
    /// Deck16 changes the port once more.
    pub fn set_up(
        &self,
        disc: &Path,
        data_dir: &Path,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<(), InstallError> {
        if !here() {
            return Err(InstallError::NotPossible(self.title.to_owned()));
        }
        if let Some(tried) = super::trial::wanted(self.title, data_dir)
            .filter(|tried| !self.tried && !tried.is_ready(data_dir))
        {
            let made = tried.set_up(disc, data_dir, cancel, tell);
            // What Deck16 knows is played as before. One that does not work
            // here is of no use either.
            let _ = match &made {
                Ok(()) => Ok(()),
                Err(
                    InstallError::Cancelled
                    | InstallError::NoSpace { .. }
                    | InstallError::WrongDisc(_),
                ) => super::trial::choose(self.title, data_dir, false),
                Err(_) => super::trial::remove(self.title, data_dir),
            };
            return made;
        }
        if self.brought(data_dir).is_some() || self.is_ready(data_dir) {
            return Ok(());
        }
        let _turn = Turn::wait(&self.turn(), cancel)?;
        // The other release may be played, in the same Windows.
        if crate::wine::HERE && self.process().is_some() {
            return Err(InstallError::Running);
        }
        if self.is_finished() {
            return super::finished::set_up(self, disc, data_dir, cancel, tell);
        }
        self.keeping(data_dir, || self.build_all(disc, data_dir, cancel, tell))
    }

    /// Builds, and looks after a build that is there already: its program is
    /// kept aside meanwhile and comes back when the build fails.
    fn keeping(
        &self,
        data_dir: &Path,
        build: impl FnOnce() -> Result<(), InstallError>,
    ) -> Result<(), InstallError> {
        // What a build that was cut off left aside is the program to keep,
        // not the half of one that may lie in its place.
        self.bring_back(data_dir);
        if !self.is_older(data_dir) {
            return build();
        }
        let program = self.program(data_dir);
        let before = program.with_extension(BEFORE);
        // A copy, not another name for the same file: a linker may write
        // into the file that is there.
        fs::copy(&program, &before).map_err(write_error(&before))?;
        let built = build();
        match &built {
            Ok(()) => {
                let _ = fs::remove_file(&before);
            }
            Err(error) => {
                let back = crate::patient::rename(&before, &program).is_ok();
                if back && !matches!(error, InstallError::Cancelled) {
                    let kept = self.folder(data_dir).join(KEPT);
                    let _ = fs::write(kept, self.made());
                    // Nothing builds here again before Deck16 changes the
                    // port once more: what only the build needs can go.
                    let root = self.root(data_dir);
                    for part in self.only_for_building {
                        let _ = fs::remove_dir_all(in_folder(&root, part));
                    }
                }
            }
        }
        built
    }

    /// What of a port stays where it is when a release is laid over it, from
    /// the port's folder: the marks of the build to play, that build's own
    /// folder (the program, the copy of it kept aside while it is built again,
    /// what Deck16 laid beside it) and the game's files from the disc. A
    /// setup copies only those of them that are missing.
    fn stays_over_releases(&self) -> Vec<PathBuf> {
        let root = Path::new(self.root);
        let mut stays = vec![
            PathBuf::from(READY),
            PathBuf::from(KEPT),
            root.join("assets"),
        ];
        if let Some(beside) = Path::new(self.program).parent() {
            stays.push(root.join(beside));
        }
        stays
    }

    /// Removes code that a build left which never came to its end, when it
    /// is not of this state of the port: it was unpacked for another release,
    /// or for other changes of Deck16's, and the changes of now would not fit
    /// it. What is of this state stays, and the build goes on from there.
    fn clear_code_of_before(&self, root: &Path) {
        if !matches!(self.build, Build::FromCode { .. }) {
            return;
        }
        if fs::read_to_string(root.join(CODE_OF)).is_ok_and(|of| of == self.made()) {
            return;
        }
        for part in self.only_for_building {
            let _ = fs::remove_dir_all(in_folder(root, part));
        }
    }

    fn build_all(
        &self,
        disc: &Path,
        data_dir: &Path,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<(), InstallError> {
        if crate::wine::HERE {
            crate::wine::set_up(self.title, cancel, &mut |now| {
                tell(Progress {
                    overall: now.overall / 10,
                    ..now
                });
            })?;
        }
        let folder = self.folder(data_dir);
        let parent = folder.parent().unwrap_or(&folder);
        fs::create_dir_all(parent).map_err(write_error(parent))?;
        if let Some(free) = crate::install::free_space(parent).filter(|free| *free < self.space) {
            return Err(InstallError::NoSpace {
                needed: self.space,
                free,
            });
        }
        let root = self.root(data_dir);
        let python = in_folder(&root, self.python);
        let downloads = data_dir.join(DOWNLOADS_DIR_NAME);
        // A port that brings its own setup is laid anew whenever what lies
        // there is not of this state: a build that was stopped under another
        // release, or under other changes of Deck16's, left code that the
        // setup would go on with.
        let of_this = fs::read_to_string(root.join(CODE_OF)).is_ok_and(|made| made == self.made());
        let anew = matches!(self.build, Build::OwnSetup { .. }) && !of_this && !self.tried;
        if anew || !in_folder(&root, self.release_mark()).is_file() {
            // Only the user has the file of a release that was brought.
            if self.tried {
                return Err(InstallError::NoSource);
            }
            let mark = format!("{}/{}", self.root, self.release_mark());
            let from = [(self.top, folder.as_path())];
            let stays = self.stays_over_releases();
            let stays: Vec<&Path> = stays.iter().map(PathBuf::as_path).collect();
            unpack(
                self.file,
                &from,
                &mark,
                &stays,
                &downloads,
                cancel,
                &mut |now| {
                    tell(Progress {
                        overall: 100 + now.overall / 20,
                        ..now
                    });
                },
            )?;
        } else {
            self.clear_code_of_before(&root);
        }
        let code_of = root.join(CODE_OF);
        fs::write(&code_of, self.made()).map_err(write_error(&code_of))?;
        if let Build::FromCode {
            toolkit: (file, top, into),
            tools_from,
            own_patches,
            ..
        } = self.build
        {
            // What only the build needs goes away after it, the port's own
            // code with it (only_for_building), while the rest of the release
            // stays: a port that is built again, because Deck16 changes more
            // of it by now, takes its code from the release once more.
            let own = ["src", "tools", own_patches];
            if own.iter().any(|part| !in_folder(&root, part).is_dir()) {
                let places: Vec<(String, PathBuf)> = own
                    .iter()
                    .map(|part| {
                        let from = format!("{}/{}/{part}", self.top, self.root);
                        (from, in_folder(&root, part))
                    })
                    .collect();
                let parts: Vec<(&str, &Path)> = places
                    .iter()
                    .map(|(from, to)| (from.as_str(), to.as_path()))
                    .collect();
                unpack(
                    self.file,
                    &parts,
                    "main.c",
                    &[],
                    &downloads,
                    cancel,
                    &mut |now| {
                        tell(Progress {
                            overall: 125 + now.overall / 40,
                            ..now
                        });
                    },
                )?;
            }
            let kit = in_folder(&root, into);
            if !kit.join("CMakeLists.txt").is_file() {
                unpack(
                    file,
                    &[(top, &kit)],
                    "CMakeLists.txt",
                    &[],
                    &downloads,
                    cancel,
                    &mut |now| {
                        tell(Progress {
                            overall: 150 + now.overall / 40,
                            ..now
                        });
                    },
                )?;
            }
            if !python.is_file() {
                let tools = Port::known(tools_from).ok_or(InstallError::NoPlace)?;
                let runtime = python
                    .parent()
                    .and_then(Path::parent)
                    .ok_or(InstallError::NoPlace)?;
                let base = format!("{}/{}", tools.top, tools.root);
                let (from_runtime, from_disc_reader) =
                    (format!("{base}/runtime"), format!("{base}/tools/xiso.py"));
                let reader = runtime.join("xiso.py");
                let from = [
                    (from_runtime.as_str(), runtime),
                    (from_disc_reader.as_str(), reader.as_path()),
                ];
                unpack(
                    tools.file,
                    &from,
                    "python/python.exe",
                    &[],
                    &downloads,
                    cancel,
                    &mut |now| {
                        tell(Progress {
                            overall: 175 + now.overall / 40,
                            ..now
                        });
                    },
                )?;
                find_toolkit_here(runtime, into)?;
            }
            // Once, and the toolkit says so: Deck16's own changes come on top
            // of these, some in the same files, and after them the release's
            // patches no longer find their places. A build that stopped
            // half-way goes on from here.
            let laid = kit.join(OWN_PATCHES_LAID);
            if !laid.is_file() {
                for entry in fs::read_dir(root.join(own_patches)).map_err(write_error(&root))? {
                    let path = entry.map_err(write_error(&root))?.path();
                    if path
                        .extension()
                        .is_some_and(|extension| extension == "patch")
                    {
                        let diff = fs::read_to_string(&path).map_err(write_error(&path))?;
                        patch_tree(&kit, &diff).map_err(write_error(&kit))?;
                    }
                }
                fs::write(&laid, "").map_err(write_error(&laid))?;
            }
        }
        let program = self.program(data_dir);
        if let Some(beside) = program.parent().filter(|_| crate::wine::HERE) {
            tell(at(Step::LoadPort, 230, 0, 0));
            crate::wine::add_shader_compiler(beside, cancel)?;
        }
        let mut plain = self.patches.is_empty();
        for (file, diff) in self.patches {
            let path = in_folder(&root, file);
            match patch(&path, diff) {
                // A release nobody has seen here may do that work itself.
                Err(_) if self.tried => plain |= file.ends_with(SOUND_PART),
                laid => laid.map_err(write_error(&path))?,
            }
        }
        self.build(disc, &root, &python, plain, cancel, tell)?;
        if !program.is_file() {
            return Err(InstallError::NotSetUp(program));
        }
        let ready = folder.join(READY);
        fs::write(&ready, self.made()).map_err(write_error(&ready))?;
        let _ = fs::remove_file(folder.join(KEPT));
        // Built is built: what made it takes room nobody needs.
        for part in self.only_for_building {
            let _ = fs::remove_dir_all(in_folder(&root, part));
        }
        tell(at(Step::Finish, 1000, 0, 0));
        Ok(())
    }

    /// Has the setup of the port copy the disc and build the game.
    fn build(
        &self,
        disc: &Path,
        root: &Path,
        python: &Path,
        plain: bool,
        cancel: &Cancel,
        tell: &mut dyn FnMut(Progress),
    ) -> Result<(), InstallError> {
        // What is left of a build whose Deck16 was ended by force would work
        // on the same files.
        crate::wine::end_all(self.title);
        let driver = root.join(DRIVER);
        let text = match self.build {
            Build::OwnSetup { setup } => driver_text(setup, plain),
            Build::FromCode { builder, .. } => builder.to_owned(),
            Build::Finished => String::new(),
        };
        fs::write(&driver, text).map_err(write_error(&driver))?;
        let mut command = host(self.title, python).ok_or(InstallError::NoPlace)?;
        command
            .arg("-u")
            .arg(windows_path(&driver))
            .arg(windows_path(disc))
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(write_error(python))?;
        // On Windows what it starts would go on without it.
        #[cfg(windows)]
        let (together, mut held) = (crate::windows::Together::with(&child), false);
        #[cfg(target_os = "macos")]
        let mut slow = crate::wine::Slow::new(root);
        let Some(out) = child.stdout.take() else {
            return Err(InstallError::NotSetUp(python.to_owned()));
        };
        // The lines come in a thread, so that a cancel is heard in between.
        let (send, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut refused = false;
        let stop = |child: &mut Child| {
            let _ = child.kill();
            let _ = child.wait();
            crate::wine::end_all(self.title);
        };
        loop {
            if let Err(stopped) = cancel.check() {
                stop(&mut child);
                return Err(stopped);
            }
            #[cfg(windows)]
            if let Some(together) = together
                .as_ref()
                .filter(|_| AT_PLAY.load(Ordering::Relaxed) != held)
            {
                held = !held;
                together.hold_back(held);
            }
            #[cfg(target_os = "macos")]
            slow.hold_back(AT_PLAY.load(Ordering::Relaxed));
            match lines.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(line) => {
                    if let Some(now) = progress(&line) {
                        tell(now);
                    }
                    refused |= line.starts_with("deck16-refused");
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let status = child.wait().map_err(write_error(python))?;
        crate::wine::end_all(self.title);
        // Ended from outside is no sign that it cannot be built here.
        cancel.check()?;
        if ENDING.load(Ordering::Relaxed) {
            return Err(InstallError::Cancelled);
        }
        let _ = fs::remove_file(&driver);
        if refused {
            Err(InstallError::WrongDisc(disc.to_owned()))
        } else if status.success() {
            Ok(())
        } else {
            Err(InstallError::NotSetUp(root.to_owned()))
        }
    }

    /// Its settings with the picture, and whether they are those of the port
    /// that comes finished.
    fn picture_file(&self, data_dir: &Path) -> Option<(PathBuf, bool)> {
        if self.plays_finished(data_dir) {
            return Some((super::finished::settings(self.title)?, true));
        }
        Some((settings_folder(self.title)?.join(video(self.title)), false))
    }

    /// How finely it draws. `None`: as the player set it in the game itself.
    pub fn picture(&self, data_dir: &Path) -> Option<Picture> {
        let (file, finished) = self.picture_file(data_dir)?;
        super::picture::read(&file, finished, crate::card::is_modest())
    }

    /// Writes how finely it is to draw into its own settings.
    pub fn choose_picture(&self, data_dir: &Path, picture: Picture) -> io::Result<()> {
        let missing = || io::Error::from(io::ErrorKind::NotFound);
        let (file, finished) = self.picture_file(data_dir).ok_or_else(missing)?;
        super::picture::write(&file, finished, picture, crate::card::is_modest())
    }

    /// Whether what is played ends and starts itself again for every map.
    pub fn starts_itself_again(&self, data_dir: &Path) -> bool {
        !self.plays_finished(data_dir)
    }

    /// The process the game runs in now. It starts itself again for every
    /// map. On Windows nothing waits until the last of them is over; under
    /// Wine what [`Port::play`] starts does, but the next one is none of it.
    pub fn process(&self) -> Option<u32> {
        #[cfg(windows)]
        return crate::windows::process_of(Path::new(self.program).file_name()?);
        #[cfg(not(windows))]
        return crate::wine::newest_of(Path::new(self.program).file_name()?.to_str()?);
    }

    /// Starts the game. It starts itself again for every map; what Deck16
    /// follows lasts until the last of them is over.
    pub fn play(&self, data_dir: &Path, disc: &Path, screen: Screen) -> Result<Child, PlayError> {
        // On a Mac both releases of a game run in one Windows, and what ends
        // a build there would end the game with it.
        if crate::wine::HERE && !self.tried && self.is_any_building() {
            return Err(PlayError::BeingBuilt(self.title.to_owned()));
        }
        if let Some(other) = self.brought(data_dir).or_else(|| self.older(data_dir)) {
            return other.play(data_dir, disc, screen);
        }
        if self.is_finished() && self.is_ready(data_dir) {
            return super::finished::play(self, data_dir, disc, screen);
        }
        let missing = || PlayError::NotInstalled(self.title.to_owned());
        // While it is built its program is not whole; the build of before
        // comes back when that ends badly, and is played then.
        if !self.is_playable(data_dir) || self.is_building() {
            return Err(missing());
        }
        self.bring_back(data_dir);
        let root = self.root(data_dir);
        let program = self.program(data_dir);
        if !program.is_file() {
            return Err(missing());
        }
        let log = root.join("play_log.txt");
        let mut command = game_command(self.title, &program).ok_or_else(missing)?;
        command.current_dir(&root);
        for (name, value) in self.switches {
            command.env(name, value);
        }
        if crate::wine::HERE {
            for (name, value) in self.in_wine {
                command.env(name, value);
            }
        }
        #[cfg(target_os = "linux")]
        unheld(&mut command);
        let modest = crate::card::is_modest();
        let most = limit(crate::wine::at_most(), modest);
        command.env("RECOMP_FPS_LIMIT", most.to_string());
        if let Some(settings) = settings_folder(self.title) {
            // Where that cannot be written, the game draws as on the Xbox.
            let _ = lay_picture(self.title, &settings, modest);
            let shown = crate::fine::shows_fps(data_dir, self.title);
            let _ = lay_counter(&settings.join(video(self.title)), shown);
        }
        let fullscreen = if screen == Screen::Window { "0" } else { "1" };
        command
            .env("RECOMP_FULLSCREEN", fullscreen)
            .env("RECOMP_LOG", windows_path(&log));
        for name in [
            "RECOMP_RELAUNCH_PAGE",
            "RECOMP_RELAUNCH_COUNT",
            "RECOMP_LOG_BASE",
        ] {
            command.env_remove(name);
        }
        launch(command)
    }

    /// The program of the release that is played.
    fn played(&self, data_dir: &Path) -> PathBuf {
        match self.brought(data_dir).or_else(|| self.older(data_dir)) {
            Some(other) => other.played(data_dir),
            None => self.program(data_dir),
        }
    }

    /// Lays its full screen over another screen than the main one, where it
    /// always goes by itself: left, top, width and height.
    pub fn lay_over(&self, data_dir: &Path, frame: (i32, i32, u32, u32)) {
        crate::wine::look_after_port(self.title, &self.played(data_dir), frame, false);
    }

    /// Puts its window into the middle of another screen than the main one:
    /// that screen's left, top, width and height.
    pub fn move_to(&self, data_dir: &Path, screen: (i32, i32, u32, u32)) {
        crate::wine::look_after_port(self.title, &self.played(data_dir), screen, true);
    }
}

/// Fetches an archive and puts what it has at each `from` at its `to`. The
/// first `to` must then have `mark` in it.
pub(super) fn unpack(
    file: (u64, &'static str, &'static str),
    parts: &[(&str, &Path)],
    mark: &str,
    stays: &[&Path],
    downloads: &Path,
    cancel: &Cancel,
    tell: &mut dyn FnMut(Progress),
) -> Result<(), InstallError> {
    let archive = fetch(file, downloads, Step::LoadPort, cancel, tell)?;
    let Some((_, first)) = parts.first() else {
        return Ok(());
    };
    tell(at(Step::Unpack, 1000, 0, 0));
    let parent = first.parent().unwrap_or(first);
    fs::create_dir_all(parent).map_err(write_error(parent))?;
    let scratch = Scratch::beside(first, "port")?;
    let limits = ExtractLimits {
        max_total_bytes: 1024 * 1024 * 1024,
        max_entries: 20_000,
    };
    let done = extract_archive_watched(&archive, &scratch.0, &limits, &mut |_| {
        cancel.check().is_ok()
    });
    cancel.check()?;
    done?;
    for (index, (from, to)) in parts.iter().enumerate() {
        let content = in_folder(&scratch.0, from);
        let wrong = || InstallError::WrongFile("github.com".to_owned());
        if index == 0 && !in_folder(&content, mark).is_file() {
            return Err(wrong());
        }
        if content.symlink_metadata().is_err() {
            return Err(wrong());
        }
        if to.is_dir() && index == 0 && !stays.is_empty() {
            lay_over(&content, to, stays).map_err(write_error(to))?;
            continue;
        }
        if to.is_dir() {
            fs::remove_dir_all(to).map_err(write_error(to))?;
        } else if to.symlink_metadata().is_ok() {
            fs::remove_file(to).map_err(write_error(to))?;
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(write_error(parent))?;
        }
        crate::patient::rename_unpacked(&content, to).map_err(write_error(to))?;
    }
    let _ = fs::remove_file(archive);
    Ok(())
}

/// Lays a release over a port that is there. Every part the release brings
/// takes the place of the part of that name, and of what else is there only
/// `stays` stays, in its place the whole time: the build to play, with the
/// game's files, must not be gone for a moment, or a build that fails or is
/// stopped would leave nothing to go back to.
fn lay_over(release: &Path, to: &Path, stays: &[&Path]) -> io::Result<()> {
    for entry in fs::read_dir(to)? {
        let entry = entry?;
        let (name, there) = (entry.file_name(), entry.path());
        if stays.iter().any(|stay| stay.as_os_str() == name) {
            continue;
        }
        // Something that stays lies further in: only around it is cleared.
        let within: Vec<&Path> = stays
            .iter()
            .filter_map(|stay| stay.strip_prefix(&name).ok())
            .collect();
        let is_folder = there.symlink_metadata().is_ok_and(|kind| kind.is_dir());
        if !within.is_empty() && is_folder {
            let brought = release.join(&name);
            fs::create_dir_all(&brought)?;
            lay_over(&brought, &there, &within)?;
        } else if is_folder {
            fs::remove_dir_all(&there)?;
        } else {
            fs::remove_file(&there)?;
        }
    }
    for entry in fs::read_dir(release)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        // What is still there stays, or was laid over further in.
        if target.symlink_metadata().is_err() {
            crate::patient::rename_unpacked(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Python of another port's release looks for the toolkit where that port
/// has it; here it is told where this one has it.
fn find_toolkit_here(runtime: &Path, toolkit: &str) -> Result<(), InstallError> {
    let python = runtime.join("python");
    let entries = fs::read_dir(&python).map_err(write_error(&python))?;
    let wanted = format!(r"..\..\{}", toolkit.replace('/', r"\"));
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "_pth")
        {
            let text = fs::read_to_string(&path).map_err(write_error(&path))?;
            let lines: Vec<&str> = text
                .lines()
                .map(|line| {
                    if line.ends_with(r"\xboxrecomp") {
                        wanted.as_str()
                    } else {
                        line
                    }
                })
                .collect();
            fs::write(&path, lines.join("\r\n") + "\r\n").map_err(write_error(&path))?;
        }
    }
    Ok(())
}

/// Ends a process that [`Port::process`] named, without asking it.
pub fn end(process: u32) {
    #[cfg(windows)]
    crate::windows::end(process);
    // On a Mac what Deck16 started can be a shell that waits for the game.
    #[cfg(not(windows))]
    let _ = Command::new("/bin/kill")
        .args(["-KILL", &process.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Where the port of a title is kept.
pub(crate) fn folder(title: &str, data_dir: &Path) -> PathBuf {
    data_dir.join(DIR_NAME).join(title)
}

/// Ports run on Windows, and with Wine on a Mac.
fn here() -> bool {
    crate::wine::HERE || cfg!(windows)
}

/// `.` is the folder itself: left at the end of a path, everything but
/// Windows refuses to give it another name.
pub(super) fn in_folder(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .filter(|part| *part != ".")
        .fold(root.to_owned(), |at, part| at.join(part))
}

pub(super) fn at(step: Step, overall: u32, done: u64, total: u64) -> Progress {
    Progress {
        step,
        done,
        total,
        overall,
    }
}

/// A Windows program, on Windows as it is, on a Mac in Wine.
pub(super) fn host(title: &str, program: &Path) -> Option<Command> {
    if crate::wine::HERE {
        crate::wine::port_command(title, program)
    } else {
        Some(crate::wine::quiet(program))
    }
}

/// The game, and on a Mac after it a wait for whatever it started of itself.
fn game_command(title: &str, program: &Path) -> Option<Command> {
    if crate::wine::HERE {
        crate::wine::port_game_command(title, program)
    } else {
        let mut command = host(title, program)?;
        // The port does not tell Windows that it knows of enlarged screens,
        // so with 125 percent it was handed 1536 x 864 of a screen with
        // 1920 x 1080 and stretched over it. It hands this on when it starts
        // itself again for the next map.
        if cfg!(windows) {
            command.env("__COMPAT_LAYER", "HighDpiAware");
        }
        Some(command)
    }
}

/// How many pictures a second a port shows: one for every beat of
/// the screen, so that they come evenly, and 60 where nobody told the beat.
///
/// Both stood at 60 until the chip's registers were handed over without a
/// fault. Measured since on an M1 Pro in 1920 by 1080, a fight with seven
/// bots of 70 seconds each: 115 pictures a second in the first Championship,
/// 105 in its weakest second, and 113 in the second one, 98 in its weakest.
/// The game keeps its time: 63 seconds on the clock of the first one were 63
/// on the Mac's, 89 on that of the second one 89, and the sound had no gap.
///
/// Graphics built into the processor get 60 at most. On such a laptop, an
/// Intel UHD 620, the first Championship went up and down between 75 and 120
/// without a limit.
fn limit(beats: Option<u32>, modest: bool) -> u32 {
    let beats = beats.filter(|beats| *beats >= 30).unwrap_or(60);
    if modest {
        beats.min(60)
    } else {
        beats
    }
}

/// Where the ports built from the disc keep what was played, on Windows. They
/// share a folder, and each has its own by the number of its game.
pub(super) fn saves_of_built(title: &str) -> Vec<PathBuf> {
    // A test never touches what was really played on the machine it runs on.
    if cfg!(test) {
        return Vec::new();
    }
    let number = match title {
        "uc" => "49470024",
        "uc2" => "4d570021",
        _ => return Vec::new(),
    };
    let folder = settings_folder(title).into_iter();
    folder
        .flat_map(|folder| ["UDATA", "TDATA"].map(|kind| folder.join(kind).join(number)))
        .collect()
}

/// Where a port keeps the choices of its panel.
fn settings_folder(title: &str) -> Option<PathBuf> {
    let local = if crate::wine::HERE {
        crate::wine::port_settings(title)
    } else {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    };
    Some(local?.join("xboxrecomp"))
}

/// The file in it with the choices for the picture.
fn video(title: &str) -> &'static str {
    match title {
        "uc" => "uc_video.ini",
        _ => "ucc2_video.ini",
    }
}

/// Beside those choices: that Deck16 has looked for lines too many.
const LINES_SEEN: &str = "deck16-lines-seen";

/// The picture a port starts with, until the player chooses another in its
/// panel (F1): 16:9 with more to see at the sides, where the Xbox had 4:3,
/// and for the first Championship 1080 lines, which the second one has in its
/// code. The ports know no other wide shape; on a screen of 16:10 a narrow
/// bar stays above and below.
///
/// Graphics built into the processor get 720 lines. Measured on an Intel UHD
/// 620, on one map: 55 to 60 pictures a second where 1080 lines gave 48 to
/// 57 with the graphics busy all the time.
///
/// It goes into the port's own settings and not with the start: the first
/// one starts itself again for every map and hands on what it was started
/// with, which would undo there what was chosen in the panel. The panel
/// writes all of its settings at once, so one that is there was chosen, or
/// was there when something was.
fn lay_picture(title: &str, settings: &Path, modest: bool) -> io::Result<()> {
    const SECTION: &str = "video";
    let file = settings.join(video(title));
    let before = match fs::read_to_string(&file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        read => read?,
    };
    let mut lay = Vec::new();
    if title == "uc" && modest {
        // The first Deck16 for Windows laid 1080 lines on every computer, and
        // the port writes them down again as if they had been chosen. They
        // are taken back once; whoever wants them there chooses them again.
        let seen = settings.join(LINES_SEEN);
        if !seen.is_file() {
            if value_of(&before, SECTION, "height") == Some("1080") {
                lay.push(("height", super::picture::lines(Picture::Balanced, modest)));
            }
            fs::create_dir_all(settings)?;
            fs::write(seen, "")?;
        }
    }
    if value_of(&before, SECTION, "widescreen").is_none() {
        lay.extend([("widescreen", "1"), ("wide_view", "1")]);
    }
    if title == "uc" && value_of(&before, SECTION, "height").is_none() {
        lay.push(("height", super::picture::lines(Picture::Balanced, modest)));
    }
    if lay.is_empty() {
        return Ok(());
    }
    let head = format!("[{SECTION}]");
    let mut text = before;
    if !text
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(&head))
    {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push_str("\r\n");
        }
        text.push_str(&format!("{head}\r\n"));
    }
    for (key, value) in lay {
        text = with_value(&text, SECTION, key, value);
    }
    fs::create_dir_all(settings)?;
    fs::write(&file, text)
}

/// The pictures a second in a corner of the game, or not.
fn lay_counter(file: &Path, shown: bool) -> io::Result<()> {
    let text = fs::read_to_string(file)?;
    let shown = if shown { "1" } else { "0" };
    let after = crate::style::with_added(&text, "video", "fps_counter", shown);
    if after != text {
        fs::write(file, after)?;
    }
    Ok(())
}

/// How a Windows program in Wine sees a path of the Mac: on its drive Z:.
pub(super) fn windows_path(path: &Path) -> String {
    if cfg!(windows) {
        path.to_string_lossy().into_owned()
    } else {
        format!("Z:{}", path.to_string_lossy().replace('/', "\\"))
    }
}

/// How far the setup is, out of what [`driver_text`] writes.
fn progress(line: &str) -> Option<Progress> {
    let mut words = line.split(' ');
    if words.next()? != "deck16-step" {
        return None;
    }
    let part = words.next()?;
    let share: f64 = words.next()?.parse().ok()?;
    let share = share.clamp(0.0, 1.0);
    // Measured on a Mac: copying is quick, translating takes nine minutes,
    // compiling twelve.
    let (step, from, width) = match part {
        "extract" => (Step::Unpack, 250.0, 50.0),
        "translate" => (Step::BuildPort, 300.0, 300.0),
        "compile" => (Step::BuildPort, 600.0, 390.0),
        _ => return None,
    };
    // Whole numbers between 0 and 1000.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let overall = (from + width * share) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let done = (share * 1000.0) as u64;
    Some(at(step, overall, done, 1000))
}

/// The part of the second port's builder that hands the game's accesses to
/// the sound chip's registers to the model of the chip, for the first port
/// too: both are made by the same generator.
fn sound_part() -> &'static str {
    let builder = include_str!("port_drivers/uc2.py");
    let (start, end) = ("# --- sound registers\n", "# --- sound registers end");
    match (builder.find(start), builder.find(end)) {
        (Some(start), Some(end)) if start < end => &builder[start..end],
        _ => WITHOUT_SOUND_PART,
    }
}

/// The file with the functions that take them.
const SOUND_PART: &str = "apu_mmio_hook.c";
/// For a release without Deck16's changes, which has nothing to hand the
/// registers to.
const WITHOUT_SOUND_PART: &str = "def sound_without_faults():\n    pass\n";

/// The driver: it runs the setup of the port's own launcher, without its
/// window, and says how far it is in lines of its own.
fn driver_text(setup: &str, plain: bool) -> String {
    format!(
        r#"# Written by Deck16. Runs the setup of the port's own launcher.
import json, os, re, sys
from pathlib import Path
root = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.join(root, *"{setup}".split("/"))]
import uc_launcher as port
import build_clang

ROOT = Path(root)
ASSETS = ROOT / "assets"


def step(part, share):
    print(f"deck16-step {{part}} {{share:.4f}}", flush=True)


def log(line):
    print("deck16-log", str(line).replace("\n", " "), flush=True)


{sound}

# Translated only while what that made is there: Deck16 removes a built
# port's code, and a port that is built again has to be translated again.
translated = Path(root, "build", "translated.ok")
if translated.exists() and not any(Path(root, "src", "recomp", "gen").glob("recomp_[0-9]*.c")):
    translated.unlink()

compile_game = build_clang.build


def sound_first(*arguments, **named):
    try:
        # Only faster, never needed: whatever goes wrong here, each file is
        # still whole, and the game is built as it always was.
        sound_without_faults()
    except Exception as error:
        log(f"sound registers, left as they were: {{error!r}}")
    return compile_game(*arguments, **named)


build_clang.build = sound_first

try:
    port.run_setup(sys.argv[1], log, step)
except port.SetupError as error:
    print("deck16-refused", str(error).replace("\n", " "), flush=True)
    sys.exit(3)
"#,
        sound = if plain {
            WITHOUT_SOUND_PART
        } else {
            sound_part()
        }
    )
}

/// The places where a launcher of a port keeps the user's settings, for
/// the user who wants to change them by hand.
pub(crate) fn settings_files(title: &str, data_dir: &Path) -> Vec<PathBuf> {
    let Some(port) = Port::known(title) else {
        return Vec::new();
    };
    if port.is_playable(data_dir) && port.plays_finished(data_dir) {
        let own = super::finished::settings(title);
        return own.into_iter().filter(|path| path.is_file()).collect();
    }
    let assets = port.assets(data_dir).join("System");
    ["DefUser.ini", "Default.ini"]
        .into_iter()
        .map(|name| assets.join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// Applies a diff of several files, as Git writes them, to the files under
/// a folder.
fn patch_tree(base: &Path, diff: &str) -> io::Result<()> {
    for part in diff.split("diff --git a/").skip(1) {
        let Some((name, _)) = part.split_once(' ') else {
            continue;
        };
        let file = in_folder(base, name);
        let head = part.split("\n@@").next().unwrap_or_default();
        if head.lines().any(|line| line.starts_with("new file mode")) {
            lay_new(&file, part)?;
        } else {
            patch(&file, part)?;
        }
    }
    Ok(())
}

/// Writes a file that a diff brings as a whole: its added lines are all
/// there is of it. Written again it is the same file.
fn lay_new(file: &Path, part: &str) -> io::Result<()> {
    let mut text = String::new();
    for hunk in part.split("\n@@").skip(1) {
        // Not `lines`: a line end of Windows belongs to the line.
        for line in hunk.split('\n').skip(1) {
            if let Some(added) = line.strip_prefix('+') {
                text.push_str(added);
                text.push('\n');
            } else if line.starts_with("\\ No newline") {
                text.pop();
            }
        }
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, text)
}

/// Applies a unified diff to a file. Each hunk's lines before must be there;
/// where they are there more than once, the ones nearest to the line the
/// hunk names are meant. A hunk whose lines after are there already counts
/// as applied.
fn patch(file: &Path, diff: &str) -> io::Result<()> {
    let mut text = fs::read_to_string(file)?;
    for hunk in diff.split("\n@@").skip(1) {
        // " -707,3 +733,184 @@": with the hunks before it applied, its lines
        // begin at the second number.
        let named = hunk.split('+').nth(1).and_then(|rest| {
            let digits = rest.split(|sign: char| !sign.is_ascii_digit()).next()?;
            digits.parse::<usize>().ok()
        });
        let (mut before, mut after) = (String::new(), String::new());
        for line in hunk.lines().skip(1) {
            let (sign, rest) = line.split_at(line.len().min(1));
            match sign {
                " " | "" => {
                    before.push_str(rest);
                    before.push('\n');
                    after.push_str(rest);
                    after.push('\n');
                }
                "-" => {
                    before.push_str(rest);
                    before.push('\n');
                }
                "+" => {
                    after.push_str(rest);
                    after.push('\n');
                }
                _ => {}
            }
        }
        // As the diff has its lines, or with the line ends of Windows, as
        // some of a port's files have them.
        let fits = [false, true].into_iter().any(|windows| {
            let ends = |lines: &str| match windows {
                true => lines.replace('\n', "\r\n"),
                false => lines.to_owned(),
            };
            let (before, after) = (ends(&before), ends(&after));
            if text.matches(&after).count() == 1 {
                return true;
            }
            let line_of = |at: usize| text[..at].matches('\n').count() + 1;
            let mut places = text.match_indices(&before).map(|(at, _)| at);
            let at = match (places.next(), places.next(), named) {
                (Some(only), None, _) => only,
                (Some(first), Some(second), Some(named)) => [first, second]
                    .into_iter()
                    .chain(places)
                    .min_by_key(|at| line_of(*at).abs_diff(named))
                    .unwrap_or(first),
                _ => return false,
            };
            text.replace_range(at..at + before.len(), &after);
            true
        });
        if !fits {
            return Err(io::Error::other("the port's code is not as expected"));
        }
    }
    fs::write(file, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_starts_wide_until_the_player_chooses() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("xboxrecomp");
        let read = |file: &str| fs::read_to_string(settings.join(file)).unwrap();
        for (title, file, lines) in [
            ("uc", "uc_video.ini", Some("1080")),
            // The second one has its lines in its code.
            ("uc2", "ucc2_video.ini", None),
        ] {
            lay_picture(title, &settings, false).unwrap();
            let first = read(file);
            assert_eq!(value_of(&first, "video", "widescreen"), Some("1"));
            assert_eq!(value_of(&first, "video", "wide_view"), Some("1"));
            assert_eq!(value_of(&first, "video", "height"), lines);
            // What the panel wrote stays, to the letter.
            let chosen = "[video]\r\nheight=720\r\nwidescreen=0\r\nwide_view=0\r\n";
            fs::write(settings.join(file), chosen).unwrap();
            lay_picture(title, &settings, false).unwrap();
            assert_eq!(read(file), chosen);
        }
        // Other settings stay beside it.
        let other = "[game]\r\nskip_boot_waits=1\r\n[video]\r\nheight=720\r\n";
        fs::write(settings.join("uc_video.ini"), other).unwrap();
        lay_picture("uc", &settings, false).unwrap();
        let after = read("uc_video.ini");
        assert_eq!(value_of(&after, "game", "skip_boot_waits"), Some("1"));
        assert_eq!(value_of(&after, "video", "height"), Some("720"));
        assert_eq!(value_of(&after, "video", "widescreen"), Some("1"));
        // And fewer lines for graphics built into the processor.
        fs::remove_file(settings.join("uc_video.ini")).unwrap();
        lay_picture("uc", &settings, true).unwrap();
        let after = read("uc_video.ini");
        assert_eq!(value_of(&after, "video", "height"), Some("720"));
    }

    #[test]
    fn lines_too_many_for_a_weak_card_are_taken_back_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("uc_video.ini");
        let height = || {
            let text = fs::read_to_string(&file).unwrap();
            value_of(&text, "video", "height").unwrap().to_owned()
        };
        let old = "[video]\r\nheight=1080\r\nwidescreen=1\r\nwide_view=1\r\n";
        fs::write(&file, old).unwrap();
        lay_picture("uc", folder.path(), false).unwrap();
        assert_eq!(height(), "1080");
        lay_picture("uc", folder.path(), true).unwrap();
        assert_eq!(height(), "720");
        // Chosen after that, they stay.
        fs::write(&file, old).unwrap();
        lay_picture("uc", folder.path(), true).unwrap();
        assert_eq!(height(), "1080");
        // And what else was chosen is never touched.
        fs::remove_file(folder.path().join(LINES_SEEN)).unwrap();
        fs::write(&file, old.replace("1080", "2160")).unwrap();
        lay_picture("uc", folder.path(), true).unwrap();
        assert_eq!(height(), "2160");
    }

    /// A port as an older Deck16 built it: the mark of then, the program.
    fn built_before(port: &Port, data_dir: &Path) -> PathBuf {
        let program = port.program(data_dir);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "the program of before").unwrap();
        fs::write(port.folder(data_dir).join(READY), "0.0.1").unwrap();
        program
    }

    #[test]
    fn a_port_built_before_more_changes_is_built_again() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        assert!(!port.is_ready(dir.path()) && !port.is_older(dir.path()));
        let program = built_before(port, dir.path());
        assert!(!port.is_ready(dir.path()) && port.is_older(dir.path()));
        assert!(!port.is_kept(dir.path()));
        port.keeping(dir.path(), || {
            fs::write(&program, "the new program").unwrap();
            fs::write(port.folder(dir.path()).join(READY), port.made()).unwrap();
            Ok(())
        })
        .unwrap();
        assert!(port.is_ready(dir.path()));
        assert!(!port.is_older(dir.path()) && !port.is_kept(dir.path()));
        assert_eq!(fs::read_to_string(&program).unwrap(), "the new program");
        assert!(!program.with_extension(BEFORE).exists());
    }

    #[test]
    fn a_build_that_fails_leaves_the_port_of_before_to_play() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        let program = built_before(port, dir.path());
        let code = in_folder(&port.root(dir.path()), port.only_for_building[0]);
        let failed = port.keeping(dir.path(), || {
            // As a linker that stops half-way leaves it.
            fs::write(&program, "half a pro").unwrap();
            fs::create_dir_all(&code).unwrap();
            Err(InstallError::NotSetUp(program.clone()))
        });
        assert!(matches!(failed, Err(InstallError::NotSetUp(_))));
        assert_eq!(
            fs::read_to_string(&program).unwrap(),
            "the program of before"
        );
        assert!(port.is_ready(dir.path()) && port.is_kept(dir.path()));
        assert!(!port.is_older(dir.path()));
        assert!(!program.with_extension(BEFORE).exists() && !code.exists());
    }

    #[test]
    fn a_build_that_is_cancelled_is_asked_for_again() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        let program = built_before(port, dir.path());
        let stopped = port.keeping(dir.path(), || {
            fs::remove_file(&program).unwrap();
            Err(InstallError::Cancelled)
        });
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        assert_eq!(
            fs::read_to_string(&program).unwrap(),
            "the program of before"
        );
        assert!(!port.is_ready(dir.path()) && port.is_older(dir.path()));
        assert!(!port.is_kept(dir.path()));
    }

    #[test]
    fn a_port_of_before_is_played_until_the_new_one_is_built() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        assert!(!port.is_playable(dir.path()));
        let program = built_before(port, dir.path());
        // Deck16 has changed more of it since: it still plays.
        assert!(port.is_playable(dir.path()) && port.is_older(dir.path()));
        // Stopped: as before, and asked for again.
        let stopped = port.keeping(dir.path(), || {
            fs::write(&program, "half a pro").unwrap();
            Err(InstallError::Cancelled)
        });
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        assert!(port.is_playable(dir.path()) && port.is_older(dir.path()));
        assert_eq!(
            fs::read_to_string(&program).unwrap(),
            "the program of before"
        );
        // Failed: as before, and not asked for again.
        let failed = port.keeping(dir.path(), || {
            fs::remove_file(&program).unwrap();
            Err(InstallError::NotSetUp(program.clone()))
        });
        assert!(failed.is_err());
        assert!(port.is_playable(dir.path()) && !port.is_older(dir.path()));
        assert_eq!(
            fs::read_to_string(&program).unwrap(),
            "the program of before"
        );
    }

    #[test]
    fn code_left_by_a_build_for_another_release_is_not_built_on() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        let root = port.root(dir.path());
        let (code, assets) = (root.join("src/main.c"), root.join("assets/default.xbe"));
        let lay = || {
            for file in [&code, &assets] {
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, "x").unwrap();
            }
        };
        // Nothing says what it is of: from before Deck16 wrote that down.
        lay();
        port.clear_code_of_before(&root);
        assert!(!code.exists() && assets.is_file());
        // Of another release, or of other changes.
        for of in ["0.3.0 with 10 changes", "0.4.0", ""] {
            lay();
            fs::write(root.join(CODE_OF), of).unwrap();
            port.clear_code_of_before(&root);
            assert!(!code.exists() && assets.is_file(), "{of}");
        }
        // Of this one: a build that was stopped goes on with it.
        lay();
        fs::write(root.join(CODE_OF), port.made()).unwrap();
        port.clear_code_of_before(&root);
        assert!(code.is_file() && assets.is_file());
        // The first port brings its own setup and has no code to clear.
        let first = Port::known("uc").unwrap();
        let root = first.root(dir.path());
        let kept = in_folder(&root, first.only_for_building[0]).join("kept");
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::write(&kept, "x").unwrap();
        first.clear_code_of_before(&root);
        assert!(kept.is_file());
    }

    #[test]
    fn a_release_without_a_folder_of_its_own_can_be_moved() {
        let folder = tempfile::tempdir().unwrap();
        let (unpacked, port) = (folder.path().join("port-1"), folder.path().join("0.6.0"));
        fs::create_dir(&unpacked).unwrap();
        fs::write(unpacked.join("game.exe"), "").unwrap();
        fs::rename(in_folder(&unpacked, FINISHED_UC2.top), &port).unwrap();
        assert!(port.join("game.exe").is_file());
        assert!(in_folder(&port, "a/b").ends_with("0.6.0/a/b"));
    }

    #[test]
    fn a_release_laid_over_a_port_leaves_the_build_to_play() {
        let port = Port::known("uc").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (to, release) = (dir.path().join("port"), dir.path().join("release"));
        let lay = |under: &Path, files: &[(&str, &str)]| {
            for (file, text) in files {
                let file = in_folder(under, file);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
        };
        lay(
            &to,
            &[
                (READY, "1.0.1 with 1 changes"),
                ("Setup.exe", "old"),
                ("files/assets/System/User.ini", "the player's"),
                ("files/build/game/uc_recomp.exe", "to play"),
                ("files/build/game/uc_recomp.before", "kept aside"),
                ("files/build/game/d3dcompiler_47.dll", "laid beside"),
                ("files/build/translated.ok", "ok"),
                ("files/play_log.txt", "a log"),
                ("files/src/old.c", "of the release before"),
                (&format!("files/{CODE_OF}"), "1.0.1 with 1 changes"),
            ],
        );
        lay(
            &release,
            &[
                ("Setup.exe", "new"),
                ("files/src/new.c", "of this release"),
                ("files/runtime/python/python.exe", "python"),
            ],
        );
        let stays = port.stays_over_releases();
        let stays: Vec<&Path> = stays.iter().map(PathBuf::as_path).collect();
        lay_over(&release, &to, &stays).unwrap();
        let read = |file: &str| fs::read_to_string(in_folder(&to, file)).ok();
        // The build to play, its marks and the game's files never left.
        assert_eq!(read(READY).as_deref(), Some("1.0.1 with 1 changes"));
        assert_eq!(
            read("files/build/game/uc_recomp.exe").as_deref(),
            Some("to play")
        );
        assert_eq!(
            read("files/build/game/uc_recomp.before").as_deref(),
            Some("kept aside")
        );
        assert!(read("files/build/game/d3dcompiler_47.dll").is_some());
        assert_eq!(
            read("files/assets/System/User.ini").as_deref(),
            Some("the player's")
        );
        // The release is there, and nothing of the one before beside it.
        assert_eq!(read("Setup.exe").as_deref(), Some("new"));
        assert!(read("files/src/new.c").is_some());
        assert!(read("files/runtime/python/python.exe").is_some());
        for gone in [
            "files/src/old.c",
            "files/build/translated.ok",
            "files/play_log.txt",
            &format!("files/{CODE_OF}"),
        ] {
            assert!(read(gone).is_none(), "{gone}");
        }
        // And the port counts as one that can be played and is to be built.
        let data = dir.path().join("data");
        let folder = port.folder(&data);
        fs::create_dir_all(folder.parent().unwrap()).unwrap();
        crate::patient::rename(&to, &folder).unwrap();
        assert!(port.is_playable(&data) && port.is_older(&data));
        // It says which build it is, for the log of a start.
        assert_eq!(port.built(&data).as_deref(), Some("1.0.1 with 1 changes"));
        assert_eq!(port.built(dir.path()), None);
    }

    #[test]
    fn a_port_shows_a_picture_for_every_beat_of_the_screen() {
        assert_eq!(limit(Some(120), false), 120);
        assert_eq!(limit(Some(75), false), 75);
        assert_eq!(limit(None, false), 60);
        assert_eq!(limit(Some(0), false), 60);
        assert_eq!(limit(Some(120), true), 60);
        assert_eq!(limit(Some(50), true), 50);
        for port in ["uc", "uc2"] {
            let port = Port::known(port).unwrap();
            let fixed = port.switches.iter().chain(port.in_wine);
            assert!(!fixed
                .map(|(name, _)| *name)
                .any(|name| name == "RECOMP_FPS_LIMIT"));
        }
    }

    #[test]
    fn a_brought_release_is_not_built_again_for_a_change_of_ours() {
        let brought = Port::built_here("uc").as_tried("9.9.9");
        assert_eq!(brought.made(), "9.9.9");
        let dir = tempfile::tempdir().unwrap();
        let root = brought.root(dir.path());
        fs::create_dir_all(brought.program(dir.path()).parent().unwrap()).unwrap();
        fs::write(brought.program(dir.path()), b"").unwrap();
        fs::write(brought.folder(dir.path()).join(READY), "9.9.9").unwrap();
        let more = Port {
            patches: &[],
            ..brought
        };
        assert!(brought.is_ready(dir.path()) && more.is_ready(dir.path()));
        assert!(root.starts_with(brought.folder(dir.path())));
    }

    #[test]
    fn a_port_is_not_started_while_it_is_built() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        built_before(port, dir.path());
        assert!(!port.is_building());
        let turn = Turn::wait(&port.turn(), &Cancel::default()).unwrap();
        assert!(port.is_building());
        let refused = port.play(dir.path(), dir.path(), Screen::Window);
        assert!(if crate::wine::HERE {
            matches!(refused, Err(PlayError::BeingBuilt(_)))
        } else {
            matches!(refused, Err(PlayError::NotInstalled(_)))
        });
        drop(turn);
        assert!(!port.is_building());
    }

    #[test]
    fn a_build_cut_off_by_closing_deck16_leaves_the_program_of_before() {
        let port = Port::built_here("uc2");
        let dir = tempfile::tempdir().unwrap();
        let program = built_before(port, dir.path());
        let before = program.with_extension(BEFORE);
        // As a build leaves it that nobody could end: the program of before
        // aside, and half a new one in its place, or none.
        for half in [Some("half a pro"), None] {
            crate::patient::rename(&program, &before).unwrap();
            if let Some(half) = half {
                fs::write(&program, half).unwrap();
            }
            assert!(port.is_playable(dir.path()));
            port.bring_back(dir.path());
            assert_eq!(
                fs::read_to_string(&program).unwrap(),
                "the program of before"
            );
            assert!(!before.exists() && port.is_older(dir.path()));
        }
        // The next build keeps that one aside, not the half.
        crate::patient::rename(&program, &before).unwrap();
        fs::write(&program, "half a pro").unwrap();
        let stopped = port.keeping(dir.path(), || Err(InstallError::Cancelled));
        assert!(matches!(stopped, Err(InstallError::Cancelled)));
        assert_eq!(
            fs::read_to_string(&program).unwrap(),
            "the program of before"
        );
        // A copy left lying beside a build that did end is only removed.
        fs::write(&program, "the new program").unwrap();
        fs::write(port.folder(dir.path()).join(READY), port.made()).unwrap();
        fs::write(&before, "the program of before").unwrap();
        port.bring_back(dir.path());
        assert_eq!(fs::read_to_string(&program).unwrap(), "the new program");
        assert!(!before.exists() && port.is_ready(dir.path()));
    }

    #[test]
    fn a_patch_is_applied_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.c");
        fs::write(&file, "one\n\ntwo\nthree\n").unwrap();
        let diff = "--- a/a.c\n+++ b/a.c\n@@ -1,4 +1,4 @@\n one\n \n-two\n+2\n three\n";
        patch(&file, diff).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "one\n\n2\nthree\n");
        // Again: it is there, nothing changes.
        patch(&file, diff).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "one\n\n2\nthree\n");
        fs::write(&file, "something else\n").unwrap();
        assert!(patch(&file, diff).is_err());
    }

    /// With uc2-recomp's own code and its toolkit as Git made them:
    /// DECK16_UC2_SOURCE=<release folder>, DECK16_UC2_PATCHED=<its toolkit
    /// with the release's patches applied by Git>.
    #[test]
    #[ignore]
    fn the_toolkit_patches_come_out_as_with_git() {
        let release = PathBuf::from(std::env::var_os("DECK16_UC2_SOURCE").unwrap());
        let patched = PathBuf::from(std::env::var_os("DECK16_UC2_PATCHED").unwrap());
        let copy = tempfile::tempdir().unwrap();
        let kit = copy.path().join("kit");
        assert!(std::process::Command::new("cp")
            .arg("-R")
            .arg(release.join("third_party/xboxrecomp"))
            .arg(&kit)
            .status()
            .unwrap()
            .success());
        let mut names: Vec<_> = fs::read_dir(release.join("patches"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        names.sort();
        let mut files = Vec::new();
        for name in names {
            let diff = fs::read_to_string(name).unwrap();
            patch_tree(&kit, &diff).unwrap();
            // Twice is once.
            patch_tree(&kit, &diff).unwrap();
            files.extend(
                diff.split("diff --git a/")
                    .skip(1)
                    .filter_map(|part| part.split_once(' ').map(|(name, _)| name.to_owned())),
            );
        }
        for file in files {
            assert_eq!(
                fs::read(kit.join(&file)).unwrap(),
                fs::read(patched.join(&file)).unwrap(),
                "{file}"
            );
        }
    }

    /// With the port's own code: DECK16_PORT_SOURCE=<folder with src>.
    #[test]
    #[ignore]
    fn the_patches_fit_the_release() {
        let root = PathBuf::from(std::env::var_os("DECK16_PORT_SOURCE").unwrap());
        let copy = tempfile::tempdir().unwrap();
        let said = [
            "hitch_sampler_ms",
            "g_phys_owner_lock",
            "mkb_under_wine",
            "stood a third too wide",
            "recomp_apu_direct",
        ];
        assert_eq!(PORTS[0].patches.len(), said.len());
        for ((file, diff), said) in PORTS[0].patches.iter().zip(said) {
            let laid = copy.path().join(file.replace('/', "_"));
            // One file can have two changes: the later one meets the earlier.
            if !laid.is_file() {
                fs::copy(root.join(file), &laid).unwrap();
            }
            let before = fs::read_to_string(&laid).unwrap();
            patch(&laid, diff).unwrap_or_else(|error| panic!("{file}: {error}"));
            let once = fs::read_to_string(&laid).unwrap();
            assert!(!before.contains(said) && once.contains(said), "{file}");
            // The line ends stay as the file has them.
            assert_eq!(
                once.matches("\r\n").count() == once.matches('\n').count(),
                before.matches("\r\n").count() == before.matches('\n').count(),
                "{file}"
            );
            // Again changes nothing: a build that stopped goes on.
            patch(&laid, diff).unwrap_or_else(|error| panic!("{file} again: {error}"));
            assert_eq!(fs::read_to_string(&laid).unwrap(), once, "{file}");
        }
    }

    /// Deck16 removes a built port's code, but not the mark its launcher
    /// leaves when the game is translated: with the mark and without the
    /// code the launcher would compile nothing and the build would fail.
    #[test]
    fn a_port_that_is_built_again_is_translated_again() {
        let driver = driver_text("tools/launcher", false);
        let (gone, setup) = (
            driver.find("translated.unlink()").unwrap(),
            driver.find("port.run_setup(").unwrap(),
        );
        assert!(gone < setup);
        assert!(driver.contains(r#"Path(root, "build", "translated.ok")"#));
    }

    #[test]
    fn lines_that_are_there_twice_are_changed_where_the_hunk_says() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file.c");
        let twice = "    }\n    return 0;\n}\n";
        let whole = |first: &str, second: &str| {
            format!("int one(void)\n{{\n    if (x) {{\n{first}\nint two(void)\n{{\n    if (y) {{\n{second}")
        };
        fs::write(&file, whole(twice, twice)).unwrap();
        // The second place: the hunk says line 8.
        let diff = "--- a/file.c\n+++ b/file.c\n\
            @@ -8,3 +8,4 @@ int two(void)\n     }\n+    done();\n     return 0;\n }\n";
        let changed = "    }\n    done();\n    return 0;\n}\n";
        for _ in 0..2 {
            patch(&file, diff).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), whole(twice, changed));
        }
        // Without a line to go by, twice is nowhere.
        fs::write(&file, whole(twice, twice)).unwrap();
        let unnamed =
            "--- a/file.c\n+++ b/file.c\n@@ @@\n     }\n+    done();\n     return 0;\n }\n";
        assert!(patch(&file, unnamed).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), whole(twice, twice));
    }

    #[test]
    fn a_diff_can_bring_a_file_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("old.c"), "one\ntwo\n").unwrap();
        let diff = "From: someone\n\
            diff --git a/old.c b/old.c\nindex 1..2 100644\n--- a/old.c\n+++ b/old.c\n\
            @@ -1,2 +1,2 @@\n one\n-two\n+2\n\
            diff --git a/new/part.h b/new/part.h\nnew file mode 100644\nindex 0..3\n\
            --- /dev/null\n+++ b/new/part.h\n@@ -0,0 +1,3 @@\n+#pragma once\n+\n+int part(void);\n\
            diff --git a/new/open.c b/new/open.c\nnew file mode 100644\nindex 0..4\n\
            --- /dev/null\n+++ b/new/open.c\n@@ -0,0 +1,2 @@\n+a\r\n+b\n\\ No newline at end of file\n\
            -- \n2.43.0\n";
        for _ in 0..2 {
            patch_tree(folder.path(), diff).unwrap();
            let read = |name: &str| fs::read_to_string(folder.path().join(name)).unwrap();
            assert_eq!(read("old.c"), "one\n2\n");
            assert_eq!(read("new/part.h"), "#pragma once\n\nint part(void);\n");
            assert_eq!(read("new/open.c"), "a\r\nb");
        }
    }

    #[test]
    fn a_patch_keeps_the_line_ends_of_windows() {
        let folder = tempfile::tempdir().unwrap();
        let diff =
            "--- a/file.c\n+++ b/file.c\n@@ -1,3 +1,4 @@\n one\n-two\n+2\n+and a half\n three\n";
        for end in ["\n", "\r\n"] {
            let file = folder.path().join("file.c");
            fs::write(&file, ["zero", "one", "two", "three", ""].join(end)).unwrap();
            patch(&file, diff).unwrap();
            let after = ["zero", "one", "2", "and a half", "three", ""].join(end);
            assert_eq!(fs::read_to_string(&file).unwrap(), after);
            patch(&file, diff).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), after);
            fs::write(&file, ["zero", "one", "other", "three", ""].join(end)).unwrap();
            assert!(patch(&file, diff).is_err());
        }
    }

    /// With uc2-recomp's code as it is when Deck16's own changes are laid:
    /// DECK16_UC2_CODE=<the release, with its patches applied to its toolkit
    /// in third_party/xboxrecomp>.
    #[test]
    #[ignore]
    fn the_changes_to_the_second_port_fit_its_code() {
        let root = PathBuf::from(std::env::var_os("DECK16_UC2_CODE").unwrap());
        let copy = tempfile::tempdir().unwrap();
        let port = Port::built_here("uc2");
        for (file, diff) in port.patches {
            let laid = copy.path().join(file.replace('/', "_"));
            if !laid.is_file() {
                fs::copy(root.join(file), &laid).unwrap();
            }
            patch(&laid, diff).unwrap_or_else(|error| panic!("{file}: {error}"));
        }
        // All of them again changes nothing: a build that stopped goes on.
        for (file, diff) in port.patches {
            let laid = copy.path().join(file.replace('/', "_"));
            let once = fs::read(&laid).unwrap();
            patch(&laid, diff).unwrap_or_else(|error| panic!("{file} again: {error}"));
            assert_eq!(fs::read(&laid).unwrap(), once, "{file}");
        }
    }

    #[test]
    fn every_port_lets_one_thread_at_a_time_to_the_devices() {
        for port in PORTS {
            assert!(port.switches.contains(&("RECOMP_DISPATCH_GATE", "1")));
        }
    }

    #[test]
    fn the_first_ports_driver_hands_the_sound_registers_over_too() {
        let part = sound_part();
        assert!(part.contains("def sound_without_faults():") && part.contains("deck16_apu.h"));
        let driver = driver_text("tools/launcher", false);
        assert!(driver.contains(part) && driver.contains("build_clang.build = sound_first"));
        // What the part uses is there before it.
        let before = &driver[..driver.find(part).unwrap()];
        for name in [
            "import json, os, re, sys",
            "ROOT = ",
            "ASSETS = ",
            "def log(",
        ] {
            assert!(before.contains(name), "{name}");
        }
        // Both ports get the functions the rewritten code calls.
        for port in PORTS {
            assert!(port.patches.iter().any(|(file, diff)| {
                file.ends_with("src/apu/apu_mmio_hook.c") && diff.contains("recomp_apu_direct")
            }));
        }
    }

    /// The driver's rewrite of the generated code, run by the Python of this
    /// machine on a copy: DECK16_UC2_GENERATED=<a folder of the port with
    /// assets/default_analysis.json and src/recomp/gen as the generator left
    /// them, and with its toolkit>. The driver itself checks every function it changes (turned
    /// back, it is the original) and leaves alone what does not hold.
    #[test]
    #[ignore]
    fn the_driver_hands_the_sound_registers_over() {
        let from = PathBuf::from(std::env::var_os("DECK16_UC2_GENERATED").unwrap());
        let copy = tempfile::tempdir().unwrap();
        let (assets, generated) = (
            copy.path().join("assets"),
            copy.path().join("src/recomp/gen"),
        );
        fs::create_dir_all(&assets).unwrap();
        fs::create_dir_all(&generated).unwrap();
        let analysis = "assets/default_analysis.json";
        fs::copy(from.join(analysis), copy.path().join(analysis)).unwrap();
        // Where the port says how much of the sound chip it traps.
        let layout = "third_party/xboxrecomp/src/kernel/xbox_memory_layout.c";
        fs::create_dir_all(copy.path().join(layout).parent().unwrap()).unwrap();
        fs::copy(from.join(layout), copy.path().join(layout)).unwrap();
        for entry in fs::read_dir(from.join("src/recomp/gen")).unwrap() {
            let path = entry.unwrap().path();
            fs::copy(&path, generated.join(path.file_name().unwrap())).unwrap();
        }
        let part = sound_part();
        let script = copy.path().join("part.py");
        let run = "import json, re, sys\nfrom pathlib import Path\nROOT = Path(sys.argv[1])\n\
            ASSETS = ROOT / 'assets'\nclass Failed(RuntimeError):\n    pass\n\
            def log(line):\n    print(line)\n";
        fs::write(&script, format!("{run}{part}\nsound_without_faults()\n")).unwrap();
        let state = || {
            let mut files: Vec<_> = fs::read_dir(&generated)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            files.sort();
            files
                .into_iter()
                .map(|path| fs::read(path).unwrap())
                .collect::<Vec<_>>()
        };
        let before = state();
        let said = |what: &str| {
            let out = std::process::Command::new("python3")
                .arg(&script)
                .arg(copy.path())
                .output()
                .unwrap();
            let lines = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(
                out.status.success(),
                "{what}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            lines
        };
        let first = said("the first time");
        // The whole sound library and the few elsewhere, and none left alone.
        assert_eq!(
            first.trim(),
            "sound registers without a fault: 330 functions in 5 files, 0x30000 bytes of the chip"
        );
        let once = state();
        assert_eq!(
            once.len(),
            before.len() + 1,
            "the accessors beside the code"
        );
        assert_ne!(once, before);
        // A build that stopped goes on: a second time changes nothing.
        assert_eq!(said("again"), first);
        assert_eq!(state(), once);
    }

    #[test]
    fn every_port_has_a_page_and_a_fixed_release() {
        for port in PORTS.iter().chain([Port::newest_of_uc2()]) {
            assert!(Port::known(port.title).is_some());
            let (size, sha256, url) = port.file;
            assert!(size > 0 && sha256.len() == 64 && url.starts_with("https://github.com/"));
            match port.build {
                Build::OwnSetup { setup } => {
                    assert!(driver_text(setup, false).contains("run_setup"))
                }
                Build::FromCode {
                    toolkit, builder, ..
                } => {
                    let ((size, sha256, url), _, _) = toolkit;
                    assert!(
                        size > 0 && sha256.len() == 64 && url.starts_with("https://github.com/")
                    );
                    assert!(builder.contains("deck16-step"));
                }
                Build::Finished => assert!(url.contains("Windows-x64")),
            }
        }
    }
}
