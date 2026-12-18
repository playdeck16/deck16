# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) The Deck16 Authors
#
# Builds Unreal Championship 2 from the user's disc with uc2-recomp. Written
# into the port's folder by Deck16 and run by the Python of the
# UnrealChampionshipPC release, whose compiler builds the game too: the
# port's own setup wants PowerShell, Git and Visual Studio. Steps and
# options as in the port's docs/BUILDING.md and CMakeLists.txt.
#
#     python uc2.py <disc image>
#
# Says how far it is in lines "deck16-step <part> <share>", and
# "deck16-refused <why>" for a disc that is not the right one.
import concurrent.futures as cf
import hashlib
import os
import subprocess
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parent
RUNTIME = ROOT / "runtime"
sys.path.insert(0, str(RUNTIME))
import xiso  # noqa: E402  (beside the Python, from the same release)

TOOLKIT = ROOT / "third_party" / "xboxrecomp"
ASSETS = ROOT / "assets"
BUILD = ROOT / "build"
XBE = ASSETS / "default.xbe"
# The release the port's hooks were made for (docs/BUILDING.md).
XBE_SHA1 = "1f6e3417b6a912b5d3503593fd54d9b7a92c4bd0"
EXTRA = "XMV,D3DX,DSOUND,XNET,XONLINE,WMADEC,XACTENG,XGRPH,D3D,XPP"
LIBS = ("kernel", "audio", "usb", "apu", "video", "d3d", "input", "nv2a", "platform")
NOT_WINDOWS = {"d3d8_gl.c", "keyboard_sdl.c", "win32_compat.c", "fb_present_sdl.c"}
DEFINES = ["-DNOMINMAX", "-DWIN32_LEAN_AND_MEAN", "-D_WIN32_WINNT=0x0A00", "-DWINVER=0x0A00",
           "-DNTDDI_VERSION=0x0A00000C", "-DNDEBUG"]
FLAGS = ["-std=gnu11", "-fms-extensions", "-fno-strict-aliasing", "-fwrapv", "-fno-delete-null-pointer-checks",
         "-ffp-contract=off", "-w", "-Wno-implicit-function-declaration", "-Wno-int-conversion"]
LINK = ["d3d11", "d3dcompiler", "dxgi", "dxguid", "xinput1_4", "winmm", "dbghelp", "bcrypt", "ws2_32", "iphlpapi",
        "xaudio2_8", "hid", "setupapi", "mfplay", "mfplat", "mfreadwrite", "mfuuid", "mf", "ole32", "oleaut32", "uuid",
        "user32", "gdi32", "shell32", "advapi32", "kernel32", "m"]
# MinGW's headers make __forceinline something the code's "static" cannot
# go with; Windows's own headers are read first, with the one they expect.
COMPAT = """#ifndef DECK16_MINGW_COMPAT_H
#define DECK16_MINGW_COMPAT_H
#ifndef RC_INVOKED
#include <winsock2.h>
#include <windows.h>
#include <intrin.h>
#undef __forceinline
#define __forceinline __inline__ __attribute__((__always_inline__))
#endif
#endif
"""
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


class Failed(RuntimeError):
    pass


def step(part, share):
    print(f"deck16-step {part} {share:.4f}", flush=True)


def log(line):
    print("deck16-log", str(line).replace("\n", " "), flush=True)


def refuse(why):
    print("deck16-refused", why, flush=True)
    sys.exit(3)


def extract(iso):
    try:
        image = xiso.XIso(iso)
        entries = [entry for entry in image.walk() if not entry[1]]
    except Exception as error:  # noqa: BLE001
        refuse(f"not an Xbox disc image ({type(error).__name__}: {error})")
    program = [entry for entry in entries if entry[0].lower() == "default.xbe"]
    if not program:
        refuse("no default.xbe on the disc")
    image.f.seek(image.base + program[0][2] * xiso.SECTOR)
    if hashlib.sha1(image.f.read(program[0][3])).hexdigest() != XBE_SHA1:
        refuse("not the Unreal Championship 2 disc the port was made for")
    total, done = sum(entry[3] for entry in entries) or 1, 0
    for path, _, start, size in entries:
        target = ASSETS.joinpath(*path.split("/"))
        if not (target.is_file() and target.stat().st_size == size):
            image.extract_file(start, size, str(target))
        done += size
        step("extract", done / total)


def translate():
    done = BUILD / "translated.ok"
    generated = ROOT / "src" / "recomp" / "gen"
    # Done only while what it made is there: Deck16 removes a built port's
    # code, and a port that is built again has to be translated again.
    if done.exists() and any(generated.glob("*.c")):
        return
    done.unlink(missing_ok=True)
    BUILD.mkdir(parents=True, exist_ok=True)
    generated.mkdir(parents=True, exist_ok=True)
    functions = BUILD / "functions_eh.json"
    xbe = str(XBE)
    # Where each stage ends, as a share of the time: the analysis is most of it.
    stages = [
        (0.02, ["-m", "tools.xbe_parser", xbe, "--json", str(ASSETS / "default_analysis.json")]),
        (0.60, ["-m", "tools.disasm", xbe, "--text-only", "--force", "-v", "--extra-sections", EXTRA]),
        (0.62, ["-m", "tools.func_id", xbe, "-v"]),
        (0.63, ["-m", "tools.abi_analysis", xbe, "-v"]),
        (0.64, [str(ROOT / "tools" / "add_eh_entries.py"), "tools/disasm/output/functions.json", str(functions)]),
        (1.00, ["-m", "tools.recomp", xbe, "--all", "--split", "250", "--game-name", "Unreal Championship 2",
                "--gen-dir", str(generated), "--functions", str(functions),
                "--exclude-manual", str(ROOT / "src" / "recomp_manual.c")]),
    ]
    with open(BUILD / "translate.log", "w", encoding="utf-8") as out:
        for end, arguments in stages:
            code = subprocess.run([sys.executable, "-X", "utf8", "-u", *arguments], cwd=TOOLKIT,
                                  stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT,
                                  creationflags=NO_WINDOW).returncode
            if code:
                raise Failed(f"translating stopped at {arguments[1]} with {code}")
            step("translate", end)
    done.write_text("ok")


def memory_gb():
    import ctypes

    class Status(ctypes.Structure):
        _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [
            (f"v{i}", ctypes.c_ulonglong) for i in range(7)]
    status = Status(length=ctypes.sizeof(Status))
    ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status))
    return status.v1 / 2 ** 30


def run(command, what):
    result = subprocess.run([str(part) for part in command], cwd=ROOT, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=NO_WINDOW)
    if result.returncode:
        raise Failed(f"{what}: {result.stdout.decode('utf-8', 'replace')[-1500:]}")


def compile_game():
    clang = RUNTIME / "llvm-mingw" / "bin"
    objects_dir = BUILD / "game" / "obj"
    objects_dir.mkdir(parents=True, exist_ok=True)
    (objects_dir / "deck16_compat.h").write_text(COMPAT)
    version = (ROOT / "tools" / "version.txt").read_text().strip()
    if version.startswith("$Format") or not version:
        version = "unknown"
    (objects_dir / "version.h").write_text(f'#define UCC2_VERSION "{version}"\n')
    source = TOOLKIT / "src"
    own = [(path, "-O3") for path in (*sorted((ROOT / "src").glob("*.c")),
                                      *sorted((ROOT / "src" / "recomp" / "gen").glob("*.c")))]
    kit = [(path, "-O2") for lib in LIBS for path in sorted((source / lib).glob("*.c")) if path.name not in NOT_WINDOWS]
    includes = [ROOT / "src", ROOT / "src" / "recomp", objects_dir, TOOLKIT / "include", source,
                *(source / lib for lib in LIBS)]
    common = [clang / "clang.exe", "--target=x86_64-w64-mingw32", *DEFINES, *FLAGS,
              *(f"-I{folder}" for folder in includes), "-include", objects_dir / "deck16_compat.h"]
    todo, objects = [], []
    for path, level in own + kit:
        target = objects_dir / f"{path.parent.name}_{path.stem}.o"
        objects.append(target)
        if not target.exists():
            todo.append((path, level, target))
    todo.sort(key=lambda item: -item[0].stat().st_size)
    total, lock = len(objects), threading.Lock()
    done = total - len(todo)
    step("compile", done / total)

    def one(item):
        nonlocal done
        path, level, target = item
        part = target.with_suffix(".part")
        run([*common, level, "-c", "-o", part, path], f"compiling {path.name}")
        os.replace(part, target)
        with lock:
            done += 1
            step("compile", done / total * 0.97)

    # A generated file takes up to about 1 GB while it compiles.
    jobs = max(1, min(os.cpu_count() or 4, int(memory_gb())))
    with cf.ThreadPoolExecutor(jobs) as pool:
        for future in cf.as_completed([pool.submit(one, item) for item in todo]):
            future.result()

    def quoted(paths):
        return "\n".join('"' + str(path).replace("\\", "/") + '"' for path in paths)
    # The toolkit as a library: only what the game uses is linked.
    library = objects_dir / "libtoolkit.a"
    library.unlink(missing_ok=True)
    answers = objects_dir / "link.rsp"
    answers.write_text(quoted(objects[len(own):]), encoding="utf-8")
    run([clang / "llvm-ar.exe", "qcs", library, f"@{answers}"], "joining the toolkit")
    answers.write_text(quoted([*objects[:len(own)], library]), encoding="utf-8")
    # The toolkit asks for "xaudio2" in its code, as Visual Studio names it;
    # llvm-mingw has it as xaudio2_8, the one Windows 10 brings.
    alias = objects_dir / "libxaudio2.a"
    alias.write_bytes((RUNTIME / "llvm-mingw" / "x86_64-w64-mingw32" / "lib" / "libxaudio2_8.a").read_bytes())
    program = BUILD / "game" / "ucc2_recomp.exe"
    run([clang / "clang.exe", "--target=x86_64-w64-mingw32", "-mwindows", f"-L{objects_dir}", "-o", program, f"@{answers}",
         *(f"-l{name}" for name in LINK)], "linking the game")
    step("compile", 1.0)


def main():
    extract(sys.argv[1])
    try:
        translate()
        compile_game()
    except Failed as error:
        log(error)
        sys.exit(1)


if __name__ == "__main__":
    main()
