// SPDX-License-Identifier: GPL-3.0-only

//! Libraries of Microsoft that programs for Windows ask for and do not bring.
//!
//! The patches for Unreal and Unreal Tournament 2004 and most emulators are
//! made with Visual C++ and need its libraries; Unreal Tournament 2004 also
//! needs one for Direct3D 9. The Unreal Tournament of 2014 asks for older ones
//! of DirectX, for controllers and for its sound, and Unreal Tournament 3, a
//! 32-bit program, for others of its time. Many machines have them from some
//! other game, a fresh one has not, and then Windows says in a window of its own that a
//! file is missing. Their setups would do, with questions and the rights of
//! an administrator. Microsoft allows to put the libraries beside a program
//! as well, which takes neither; so Deck16 does that in what it installs.
//!
//! Like everything of others they are never shipped, but fetched from their
//! maker, or taken from a file the user dropped.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::extract::{extract_some, ExtractLimits};
use crate::install::common::{fetch_from, write_error, Scratch, Turn};
use crate::install::{Cancel, InstallError, Progress, Step, DOWNLOADS_DIR_NAME};

/// In the data directory, where the libraries stay for the next program.
const DIR_NAME: &str = "microsoft";

/// The sound of DirectX. Nobody asks for it by its name: a program asks
/// Windows for one of these classes, and Windows looks up which library has
/// it. The classes are the engine, what measures it, and the echo.
const SOUND_LIBRARY: &str = "xaudio2_7.dll";
#[cfg(windows)]
const SOUND_CLASSES: [&str; 3] = [
    "{5A508685-A254-4FBA-9B82-9A24B00306AF}",
    "{CAC1105F-619B-4D04-831A-44E1CBF12D57}",
    "{6A93130E-1D53-41D1-A9CF-E758800BB179}",
];

/// The file with all of DirectX 9 to 11 that Windows does not bring.
const DIRECTX: (u64, &str, &[&str]) = (
    100_275_120,
    "053f76dcbb28802e23341b6a787e3b0791c0fa5c8d4d011b1044172dbf89c73b",
    &["https://download.microsoft.com/download/8/4/A/84A35BF1-DAFE-4AE8-82AF-AD2AE20B6B14/directx_Jun2010_redist.exe"],
);

/// How the libraries lie in what is fetched.
enum Packed {
    /// In archives in an archive that is a part of a setup: where that
    /// begins, how long it is, and the names of the inner ones.
    Setup(u64, u64, &'static [&'static str]),
    Archive,
}

/// What a program is made for, as its header says: 64 bits, or 32.
const BITS_64: u16 = 0x8664;
const BITS_32: u16 = 0x14C;

/// Parts that lie elsewhere in a game, from the folder of its program, and
/// without which it ends at its start: the Unreal Tournament of 2014 has one
/// for the lights of a keyboard. What they ask for goes beside the program,
/// where Windows looks first.
const PARTS: [&str; 1] = ["../../../UnrealTournament/Plugins/CorsairRGB/Binaries/Win64"];

struct Package {
    name: &'static str,
    machine: u16,
    /// Size, checksum and the places, best first.
    file: (u64, &'static str, &'static [&'static str]),
    packed: Packed,
    /// The version of the libraries. Windows may have older ones, with which
    /// a program of today ends without a word.
    version: [u16; 4],
    /// The libraries: the name a program asks for, the one in the archive,
    /// and the checksum.
    libraries: &'static [(&'static str, &'static str, &'static str)],
}

static PACKAGES: [Package; 5] = [
    Package {
        name: "Microsoft Visual C++",
        machine: BITS_64,
        file: (
            25_635_768,
            "cc0ff0eb1dc3f5188ae6300faef32bf5beeba4bdd6e8e445a9184072096b713b",
            &[
                // What https://aka.ms/vs/17/release/vc_redist.x64.exe leads to.
                "https://download.visualstudio.microsoft.com/download/pr/ced55bd0-7b56-4221-832d-ba87f2f40e8c/CC0FF0EB1DC3F5188AE6300FAEF32BF5BEEBA4BDD6E8E445A9184072096B713B/VC_redist.x64.exe",
            ],
        ),
        packed: Packed::Setup(0xA7848, 24_939_223, &["a12"]),
        version: [14, 44, 35211, 0],
        libraries: &[
            (
                "vcruntime140.dll",
                "vcruntime140.dll_amd64",
                "d5e4d9a3e835fa679450145d6a7d94e36573a509317111904d9b3712c30d9066",
            ),
            (
                "vcruntime140_1.dll",
                "vcruntime140_1.dll_amd64",
                "1f2d41c4aa5db0bc33ebf7b66d72943a817d7ce6cbe880502a9403823633093f",
            ),
            (
                "msvcp140.dll",
                "msvcp140.dll_amd64",
                "0f885b509a685d2bbfa652fed26b5fb31d88fbdab0a978c641d1c7b8aa460aa9",
            ),
            (
                "msvcp140_1.dll",
                "msvcp140_1.dll_amd64",
                "bfad5aef4c63a669e3c140655cdfdf395b6c979b400a447bd5dcb65ed8826c3d",
            ),
            (
                "msvcp140_2.dll",
                "msvcp140_2.dll_amd64",
                "3ea06f0ee098b4823cb79599df3780e7f23cce52c19aac31d2a0d47efe33a5e9",
            ),
            (
                "vcomp140.dll",
                "vcomp140.dll_amd64",
                "55aba23cdcd6484fbb06f4155b8ca75adfce7a881f10afd0c49457165e677164",
            ),
        ],
    },
    Package {
        name: "Microsoft Visual C++ 2013",
        machine: BITS_64,
        file: (
            7_200_744,
            "a4bba7701e355ae29c403431f871a537897c363e215cafe706615e270984f17c",
            &[
                // What https://aka.ms/highdpimfc2013x64enu leads to.
                "https://download.visualstudio.microsoft.com/download/pr/10912041/cee5d6bca2ddbcd039da727bf4acb48a/vcredist_x64.exe",
            ],
        ),
        packed: Packed::Setup(0x71C48, 6_718_755, &["a2"]),
        version: [12, 0, 0, 0],
        libraries: &[
            (
                "msvcr120.dll",
                "F_CENTRAL_msvcr120_x64",
                "753ac30c30aae62415cc225e3d057b8b6254afe280696e0a43f1a7c3132632a6",
            ),
            (
                "msvcp120.dll",
                "F_CENTRAL_msvcp120_x64",
                "3b92e964404e3f94531e7d7c4c7419561d9eca6accd98dc3979c9e3596db444c",
            ),
        ],
    },
    Package {
        name: "Microsoft Direct3D 9",
        machine: BITS_64,
        file: (
            9_833_468,
            "ead0906ae8a26c18a7525da7490127a2110f7c58f18293738283e30e97c6ea4b",
            &["https://api.nuget.org/v3-flatcontainer/microsoft.dxsdk.d3dx/9.29.952.8/microsoft.dxsdk.d3dx.9.29.952.8.nupkg"],
        ),
        packed: Packed::Archive,
        // There was never another of this name.
        version: [0; 4],
        libraries: &[(
            "d3dx9_43.dll",
            "build/native/release/bin/x64/D3DX9_43.dll",
            "36b84dfa0ef9d3ff3549a7ad54d2a8032bd22c879219ee1a959137c4ef8786c4",
        )],
    },
    Package {
        name: "Microsoft DirectX",
        machine: BITS_64,
        file: DIRECTX,
        packed: Packed::Setup(
            0x25F98,
            100_094_202,
            &[
                "APR2007_xinput_x64.cab",
                "Feb2010_X3DAudio_x64.cab",
                "Jun2010_XAudio_x64.cab",
                "Jun2010_D3DCompiler_43_x64.cab",
            ],
        ),
        version: [0; 4],
        libraries: &[
            (
                "xinput1_3.dll",
                "xinput1_3.dll",
                "756cad002e1553cfa1a91ebe8c1b9380ffabe0b4b1916c4a4db802396ddfbef8",
            ),
            (
                "x3daudio1_7.dll",
                "X3DAudio1_7.dll",
                "9460709339701ad471a5cabe6365355f4d586dc4fcb86507c1331839dc555446",
            ),
            (
                "xapofx1_5.dll",
                "XAPOFX1_5.dll",
                "e47dcf74d50403b376c562e4121e359e5886e42fcc60b3fa8ba53e6826854c49",
            ),
            (
                SOUND_LIBRARY,
                "XAudio2_7.dll",
                "f8636ccc37bbfc84107992b60e4226eb7237417112267ed64b08f72983ac4314",
            ),
            (
                "d3dcompiler_43.dll",
                "D3DCompiler_43.dll",
                "44c3a7e330b54a35a9efa015831392593aa02e7da1460be429d17c3644850e8a",
            ),
        ],
    },
    Package {
        name: "Microsoft DirectX (32-bit)",
        machine: BITS_32,
        file: DIRECTX,
        packed: Packed::Setup(
            0x25F98,
            100_094_202,
            &[
                "APR2007_xinput_x86.cab",
                "AUG2007_d3dx9_35_x86.cab",
                "AUG2007_d3dx10_35_x86.cab",
            ],
        ),
        version: [0; 4],
        libraries: &[
            (
                "xinput1_3.dll",
                "xinput1_3.dll",
                "8d540d484ea41e374fd0107d55d253f87ded4ce780d515d8fd59bbe8c98970a7",
            ),
            (
                "d3dx9_35.dll",
                "d3dx9_35.dll",
                "2198022938156b790e9cfb0f7997494b66a11a1ad49b395be58251d635b66b26",
            ),
            (
                "d3dx10_35.dll",
                "d3dx10_35.dll",
                "db775655fd923e29509402556f86002dd9aea062cdcdba7073e1057a67b5ce50",
            ),
            (
                "d3dcompiler_35.dll",
                "d3dcompiler_35.dll",
                "5a866cdf74f981e783624dafb0e72f133ad9f9b293856d7a18c7558fa357beb1",
            ),
        ],
    },
];

/// Every file that is fetched for this, with the name of what it is.
pub(crate) fn files() -> impl Iterator<Item = (&'static str, (u64, &'static str, &'static str))> {
    // Those for 32 bits lie in a file that is there already.
    let all = PACKAGES.iter().filter(|all| all.machine == BITS_64);
    all.map(|package| {
        let (size, sha256, urls) = package.file;
        (package.name, (size, sha256, urls[0]))
    })
}

/// Puts beside the programs in `folder` what they ask for and neither bring
/// nor find in Windows. Answers whether anything was missing. Only Windows
/// needs this; Wine has its own.
pub fn complete(folder: &Path, data_dir: &Path, cancel: &Cancel) -> Result<bool, InstallError> {
    if !cfg!(windows) {
        return Ok(false);
    }
    let Some(windows) = std::env::var_os("SystemRoot") else {
        return Ok(false);
    };
    complete_with(folder, &PathBuf::from(windows), data_dir, cancel)
}

fn complete_with(
    folder: &Path,
    windows: &Path,
    data_dir: &Path,
    cancel: &Cancel,
) -> Result<bool, InstallError> {
    let mut changed = false;
    for package in &PACKAGES {
        let mut asked = asked_in(folder, package.machine);
        for part in PARTS {
            asked.extend(asked_in(&folder.join(part), package.machine));
        }
        // The names say it the wrong way round.
        let system = windows.join(match package.machine {
            BITS_32 => "SysWOW64",
            _ => "System32",
        });
        let lacking = package.libraries.iter().any(|(name, ..)| {
            asked.contains(*name)
                && !folder.join(name).is_file()
                && version_of(&system.join(name)) < Some(package.version)
        });
        if !lacking {
            continue;
        }
        let kept = kept(package, data_dir, cancel)?;
        // All of them, for they ask for each other and have to be alike.
        for (name, ..) in package.libraries {
            let target = folder.join(name);
            if !target.is_file() {
                fs::copy(kept.join(name), &target).map_err(write_error(&target))?;
            }
        }
        changed = true;
    }
    Ok(changed)
}

/// Has Windows itself get the libraries of Visual C++, for a program that
/// does not take them from anywhere else: RPCS3 looks where they lie and
/// ends if that is its own folder. Their setup asks for the rights of an
/// administrator. Answers whether they are there now.
pub fn put_into_windows(
    folder: &Path,
    data_dir: &Path,
    cancel: &Cancel,
) -> Result<bool, InstallError> {
    let package = &PACKAGES[0];
    let Some(windows) = std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) else {
        return Ok(true);
    };
    // Whatever was laid beside it before.
    for (name, ..) in package.libraries {
        let _ = fs::remove_file(folder.join(name));
    }
    let system = PathBuf::from(windows).join("System32");
    let there = || {
        let mut names = package.libraries.iter().map(|(name, ..)| name);
        names.all(|name| version_of(&system.join(name)) >= Some(package.version))
    };
    if there() {
        return Ok(true);
    }
    let _turn = Turn::wait(package.name, cancel)?;
    let downloads = data_dir.join(DOWNLOADS_DIR_NAME);
    let mut tell = |_: Progress| {};
    let file = fetch_from(package.file, &downloads, Step::LoadPatch, cancel, &mut tell)?;
    // Under its own name: Windows shows it when it asks.
    let scratch = Scratch::beside(&data_dir.join(DIR_NAME), DIR_NAME)?;
    let program = scratch.0.join("VC_redist.x64.exe");
    crate::patient::rename(&file, &program).map_err(write_error(&program))?;
    let _ = fs::remove_dir(&downloads);
    std::process::Command::new(&program)
        .args(["/install", "/passive", "/norestart"])
        .status()
        .map_err(write_error(&program))?;
    Ok(there())
}

/// Lets a program in `folder` find the sound of DirectX if it got it from
/// here and Windows has none: for this user, without the rights of an
/// administrator, and until [`take_sound_back`]. Answers whether it had to.
#[cfg(windows)]
pub fn lend_sound(folder: &Path, data_dir: &Path) -> bool {
    use crate::windows::{class_is_known, lend_class};
    let library = data_dir.join(DIR_NAME).join(SOUND_LIBRARY);
    if !folder.join(SOUND_LIBRARY).is_file()
        || !library.is_file()
        || class_is_known(SOUND_CLASSES[0])
    {
        return false;
    }
    SOUND_CLASSES
        .iter()
        .all(|class| lend_class(class, &library))
}

#[cfg(not(windows))]
pub fn lend_sound(_: &Path, _: &Path) -> bool {
    false
}

/// Leaves nothing of that behind. What others have set stays.
pub fn take_sound_back(data_dir: &Path) {
    #[cfg(windows)]
    for class in SOUND_CLASSES {
        let library = data_dir.join(DIR_NAME).join(SOUND_LIBRARY);
        crate::windows::take_class_back(class, &library);
    }
    #[cfg(not(windows))]
    let _ = data_dir;
}

/// The folder with the libraries of a package, which are fetched if they are
/// not there.
fn kept(package: &Package, data_dir: &Path, cancel: &Cancel) -> Result<PathBuf, InstallError> {
    // Two programs at once would fetch the same.
    let _turn = Turn::wait(package.name, cancel)?;
    let mut folder = data_dir.join(DIR_NAME);
    if package.machine == BITS_32 {
        // Some are called like those for 64 bits.
        folder.push("x86");
    }
    if package.libraries.iter().all(|(name, _, sum)| {
        let file = folder.join(name);
        file.is_file() && is(&file, sum)
    }) {
        return Ok(folder);
    }
    fs::create_dir_all(&folder).map_err(write_error(&folder))?;
    let downloads = data_dir.join(DOWNLOADS_DIR_NAME);
    let mut tell = |_: Progress| {};
    let file = fetch_from(package.file, &downloads, Step::LoadPatch, cancel, &mut tell)?;
    let scratch = Scratch::beside(&data_dir.join(DIR_NAME), DIR_NAME)?;
    let archives = match package.packed {
        Packed::Archive => vec![file.clone()],
        Packed::Setup(begins, length, inner) => {
            let outer = scratch.0.join("outer.cab");
            cut(&file, begins, length, &outer).map_err(write_error(&outer))?;
            let into = scratch.0.join("outer");
            unpack(&outer, &into, &mut |name| inner.contains(&name), cancel)?;
            inner.iter().map(|name| into.join(name)).collect()
        }
    };
    let into = scratch.0.join("libraries");
    let mut wanted = |name: &str| {
        package
            .libraries
            .iter()
            .any(|(_, inside, _)| *inside == name)
    };
    for (index, archive) in archives.iter().enumerate() {
        unpack(archive, &into.join(index.to_string()), &mut wanted, cancel)?;
    }
    for (name, inside, sum) in package.libraries {
        let from = (0..archives.len())
            .map(|index| into.join(index.to_string()).join(inside))
            .find(|from| is(from, sum))
            .ok_or_else(|| InstallError::WrongFile("microsoft.com".to_owned()))?;
        let target = folder.join(name);
        let _ = fs::remove_file(&target);
        crate::patient::rename_unpacked(&from, &target).map_err(write_error(&target))?;
    }
    let _ = fs::remove_file(file);
    let _ = fs::remove_dir(&downloads);
    Ok(folder)
}

fn is(file: &Path, sha256: &str) -> bool {
    let sum = crate::known::sha256_of(file, &mut || true);
    sum.ok().flatten().is_some_and(|sum| sum == sha256)
}

/// Copies a part of a file into one of its own.
fn cut(file: &Path, begins: u64, length: u64, into: &Path) -> io::Result<()> {
    let mut file = File::open(file)?;
    file.seek(SeekFrom::Start(begins))?;
    let mut target = File::create(into)?;
    io::copy(&mut file.take(length), &mut target)?;
    target.flush()
}

fn unpack(
    archive: &Path,
    into: &Path,
    wanted: &mut dyn FnMut(&str) -> bool,
    cancel: &Cancel,
) -> Result<(), InstallError> {
    let limits = ExtractLimits {
        max_total_bytes: 256 * 1024 * 1024,
        max_entries: 2_000,
    };
    let done = extract_some(archive, into, &limits, wanted, &mut |_| {
        cancel.check().is_ok()
    });
    cancel.check()?;
    done?;
    Ok(())
}

/// The version a library names in itself, zeros if it names none. `None`:
/// there is no such library.
fn version_of(library: &Path) -> Option<[u16; 4]> {
    const MARK: [u8; 4] = 0xFEEF_04BD_u32.to_le_bytes();
    let bytes = fs::read(library).ok()?;
    let at = bytes.windows(4).position(|four| four == MARK);
    let half = |at: usize| {
        let bytes = bytes.get(at..at + 2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    };
    let version = at.and_then(|at| {
        Some([
            half(at + 10)?,
            half(at + 8)?,
            half(at + 14)?,
            half(at + 12)?,
        ])
    });
    Some(version.unwrap_or_default())
}

/// Every library the programs and libraries in a folder that are made for this
/// machine ask for, in small letters.
fn asked_in(folder: &Path, machine: u16) -> BTreeSet<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ending| {
                ending.eq_ignore_ascii_case("exe") || ending.eq_ignore_ascii_case("dll")
            })
        })
        .filter_map(|path| asked_by(&mut File::open(path).ok()?, machine))
        .flatten()
        .collect()
}

/// The libraries a program for Windows on this machine asks for when it is
/// started. `None` for anything else, also for what is damaged.
fn asked_by(file: &mut (impl Read + Seek), machine: u16) -> Option<Vec<String>> {
    /// A folder of old games holds no program that asks for more.
    const MOST: usize = 512;
    let mut at = |begins: u64, length: u64| {
        file.seek(SeekFrom::Start(begins)).ok()?;
        let mut bytes = Vec::new();
        file.by_ref().take(length).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    let half = |bytes: &[u8], at: usize| {
        let bytes = bytes.get(at..at + 2)?;
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    };
    let word = |bytes: &[u8], at: usize| {
        let bytes = bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let start = at(0, 64)?;
    if !start.starts_with(b"MZ") {
        return None;
    }
    // The header, the optional header with the directories, the sections.
    let header = at(u64::from(word(&start, 60)?), 24 + 240 + 96 * 40)?;
    if !header.starts_with(b"PE\0\0") || half(&header, 4)? != machine {
        return None;
    }
    let sections = usize::from(half(&header, 6)?);
    let first_section = 24 + usize::from(half(&header, 20)?);
    let imports = word(&header, 24 + if machine == BITS_32 { 104 } else { 120 })?;
    let place = |address: u32| {
        (0..sections).find_map(|index| {
            let section = header.get(first_section + index * 40..)?;
            let begins = word(section, 12)?;
            let inside = address.checked_sub(begins)?;
            (inside < word(section, 16)?)
                .then(|| u64::from(word(section, 20).unwrap_or(0)) + u64::from(inside))
        })
    };
    let mut asked = Vec::new();
    if imports == 0 {
        return Some(asked);
    }
    let table = at(place(imports)?, (MOST * 20) as u64)?;
    for entry in table.chunks_exact(20) {
        let name = word(entry, 12)?;
        if name == 0 {
            break;
        }
        let name = at(place(name)?, 128)?;
        let end = name.iter().position(|byte| *byte == 0)?;
        asked.push(String::from_utf8_lossy(&name[..end]).to_ascii_lowercase());
    }
    Some(asked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// The smallest file that asks for libraries as a program does.
    fn program(machine: u16, libraries: &[&str]) -> Vec<u8> {
        const SECTION: usize = 0x400;
        const ADDRESS: u32 = 0x2000;
        let mut bytes = vec![0; SECTION];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 0x80;
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
        bytes[0x86] = 1;
        bytes[0x94] = 240;
        let table = 0x98 + if machine == BITS_32 { 104 } else { 120 };
        bytes[table..table + 4].copy_from_slice(&ADDRESS.to_le_bytes());
        let section = 0x98 + 240;
        bytes[section + 12..section + 16].copy_from_slice(&ADDRESS.to_le_bytes());
        bytes[section + 16..section + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[section + 20..section + 24].copy_from_slice(&(SECTION as u32).to_le_bytes());
        let mut names = Vec::new();
        for library in libraries {
            let name = ADDRESS + ((libraries.len() + 1) * 20 + names.len()) as u32;
            let mut entry = [0; 20];
            entry[12..16].copy_from_slice(&name.to_le_bytes());
            bytes.extend(entry);
            names.extend(library.bytes().chain([0]));
        }
        bytes.extend([0; 20]);
        bytes.extend(names);
        bytes
    }

    #[test]
    fn a_program_says_which_libraries_it_asks_for() {
        let asked = |bytes: Vec<u8>| asked_by(&mut Cursor::new(bytes), BITS_64);
        assert_eq!(
            asked(program(0x8664, &["KERNEL32.dll", "VCRUNTIME140.dll"])).unwrap(),
            ["kernel32.dll", "vcruntime140.dll"]
        );
        assert_eq!(asked(program(0x8664, &[])).unwrap(), [""; 0]);
        // For a 32-bit program these libraries are the wrong ones.
        let old = program(BITS_32, &["XINPUT1_3.dll"]);
        assert_eq!(asked(old.clone()), None);
        assert_eq!(
            asked_by(&mut Cursor::new(old), BITS_32).unwrap(),
            ["xinput1_3.dll"]
        );
        assert_eq!(asked(b"MZ and nothing behind it".to_vec()), None);
        let whole = program(0x8664, &["VCRUNTIME140.dll"]);
        for length in 0..whole.len() {
            let _ = asked(whole[..length].to_vec());
        }
    }

    #[test]
    fn only_what_is_missing_is_put_beside_a_program() {
        let dir = tempfile::tempdir().unwrap();
        let [folder, system, data] = ["game", "system", "data"].map(|name| dir.path().join(name));
        for folder in [&folder, &system] {
            fs::create_dir_all(folder).unwrap();
        }
        let windows = system.clone();
        let system = windows.join("System32");
        fs::create_dir_all(&system).unwrap();
        let complete = || complete_with(&folder, &windows, &data, &Cancel::default());
        fs::write(
            folder.join("Game.exe"),
            program(0x8664, &["VCRUNTIME140.dll"]),
        )
        .unwrap();
        // Windows has it, so nothing is fetched and nothing comes beside it.
        let library = |major: u16| {
            let mut bytes = b"a library ".to_vec();
            bytes.extend(0xFEEF_04BD_u32.to_le_bytes());
            for part in [0, 1, 50, major, 0, 0] {
                bytes.extend(part.to_le_bytes());
            }
            bytes
        };
        fs::write(system.join("vcruntime140.dll"), library(14)).unwrap();
        assert_eq!(
            version_of(&system.join("vcruntime140.dll")),
            Some([14, 50, 0, 0])
        );
        assert!(!complete().unwrap());
        // The game brings it.
        fs::remove_file(system.join("vcruntime140.dll")).unwrap();
        fs::write(folder.join("vcruntime140.dll"), "").unwrap();
        assert!(!complete().unwrap());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        assert!(!data.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_class_is_lent_and_taken_back() {
        use crate::windows::{class_is_known, lend_class, take_class_back};
        const CLASS: &str = "{DEC16000-0000-4000-8000-0000000000D1}";
        let dir = tempfile::tempdir().unwrap();
        let [ours, theirs] = ["ours.dll", "theirs.dll"].map(|name| dir.path().join(name));
        assert!(!class_is_known(CLASS));
        assert!(lend_class(CLASS, &ours));
        assert!(class_is_known(CLASS));
        take_class_back(CLASS, &theirs);
        assert!(class_is_known(CLASS), "somebody else's stays");
        take_class_back(CLASS, &ours);
        assert!(!class_is_known(CLASS));
    }

    /// Needs the files themselves, from the folder in `DECK16_DOWNLOADS`,
    /// under their checksums as Deck16 keeps them.
    #[test]
    #[ignore = "needs the files of Microsoft"]
    fn the_libraries_come_out_of_their_files() {
        let from = PathBuf::from(std::env::var_os("DECK16_DOWNLOADS").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(data.join(DOWNLOADS_DIR_NAME)).unwrap();
        for (_, (_, sum, _)) in files() {
            fs::copy(from.join(sum), data.join(DOWNLOADS_DIR_NAME).join(sum)).unwrap();
        }
        let folder = dir.path().join("game/Engine/Binaries/Win64");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("Game.exe"),
            program(
                0x8664,
                &["VCRUNTIME140.dll", "d3dx9_43.dll", "XINPUT1_3.dll"],
            ),
        )
        .unwrap();
        // One of a part that lies elsewhere comes beside the program too.
        let part = folder.join(PARTS[0]);
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("Part.dll"), program(0x8664, &["MSVCP120.dll"])).unwrap();
        let none = dir.path().join("none");
        assert!(complete_with(&folder, &none, &data, &Cancel::default()).unwrap());
        for package in PACKAGES.iter().filter(|all| all.machine == BITS_64) {
            for (name, _, sum) in package.libraries {
                assert!(is(&folder.join(name), sum), "{name}");
            }
        }
        assert!(!complete_with(&folder, &none, &data, &Cancel::default()).unwrap());
        let old = dir.path().join("old");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("Game.exe"), program(BITS_32, &["d3dx9_35.dll"])).unwrap();
        let (_, sum, _) = DIRECTX;
        let again = data.join(DOWNLOADS_DIR_NAME);
        fs::create_dir_all(&again).unwrap();
        fs::copy(from.join(sum), again.join(sum)).unwrap();
        assert!(complete_with(&old, &none, &data, &Cancel::default()).unwrap());
        for (name, _, sum) in PACKAGES[4].libraries {
            assert!(is(&old.join(name), sum), "{name}");
        }
        #[cfg(windows)]
        if lend_sound(&folder, &data) {
            assert!(crate::windows::class_is_known(SOUND_CLASSES[2]));
            assert!(!lend_sound(&folder, &data), "it is there now");
            take_sound_back(&data);
            assert!(!crate::windows::class_is_known(SOUND_CLASSES[0]));
        }
    }
}
